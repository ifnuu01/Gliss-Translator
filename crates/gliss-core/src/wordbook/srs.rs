//! SM-2 Lite spaced-repetition scheduling, due-card queue, and study streak calculations.

use std::collections::BTreeSet;

use rusqlite::params;

use crate::ipc::{DueReviewPayload, ErrorCode, GlissError, ReviewRating, StudyPulse, WordEntry};

use super::db::{collect_rows, db_error, map_word_row, query_local_clock, WordbookDb};
use super::queries::WORDBOOK_QUERY_LIMIT;

pub const SRS_INTERVALS_DAYS: [i64; 6] = [1, 3, 7, 14, 30, 60];

/// Computes `(next_ease_level, interval_days)` cleanly using SM-2 Lite rules.
pub fn compute_next_srs_state(current_ease: u8, rating: ReviewRating) -> (u8, i64) {
    let clamped = current_ease.min(5);
    match rating {
        ReviewRating::Again => (0, 0),
        ReviewRating::Good => {
            let next_ease = clamped.saturating_add(1).min(5);
            let days = if clamped >= 5 {
                60
            } else {
                SRS_INTERVALS_DAYS[clamped as usize]
            };
            (next_ease, days)
        }
        ReviewRating::Easy => {
            let next_ease = clamped.saturating_add(2).min(5);
            let days = SRS_INTERVALS_DAYS[next_ease as usize];
            (next_ease, days)
        }
    }
}

fn civil_day_from_iso(iso: &str) -> Option<i64> {
    let mut parts = iso.trim().split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let adjusted_year = year - i64::from(month <= 2);
    let era = adjusted_year.div_euclid(400);
    let yoe = adjusted_year - era * 400;
    let adjusted_month = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * adjusted_month + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// Computes consecutive local activity days ending at `today` or `today - 1` cleanly.
pub fn compute_streak_days(today: &str, active_dates_desc: &[String]) -> u64 {
    let Some(today_day) = civil_day_from_iso(today) else {
        return 0;
    };
    let mut unique_days = BTreeSet::new();
    for raw in active_dates_desc {
        if let Some(day) = civil_day_from_iso(raw) {
            if day <= today_day {
                unique_days.insert(day);
            }
        }
    }

    let mut desc = unique_days.into_iter().rev();
    let Some(latest) = desc.next() else {
        return 0;
    };
    if latest < today_day - 1 {
        return 0;
    }

    let mut streak: u64 = 1;
    let mut expected = latest - 1;
    for day in desc {
        if day == expected {
            streak += 1;
            expected -= 1;
        } else {
            break;
        }
    }
    streak
}

impl WordbookDb {
    /// Returns cards due for spaced-repetition review (`next_review_date = '' OR <= today`),
    /// prioritizing never-reviewed cards first, then earliest due date and lowest ease level.
    pub fn get_due_review_cards(&self, limit: usize) -> Result<DueReviewPayload, GlissError> {
        let conn = self.lock_conn();
        let (today, yesterday, _) = query_local_clock(&conn)?;
        let clamped_limit = i64::try_from(limit.clamp(1, WORDBOOK_QUERY_LIMIT)).unwrap_or(300);

        let due_count_i64: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM saved_words WHERE next_review_date = '' OR next_review_date <= ?1",
                params![&today],
                |row| row.get(0),
            )
            .map_err(db_error)?;

        let mut stmt = conn
            .prepare(
                r#"
                SELECT id, term, phonetic, part_of_speech, meaning, saved_date, source_lang, target_lang, review_count, ease_level, next_review_date, last_reviewed_epoch, example_sentence, notes, tags
                FROM saved_words
                WHERE next_review_date = '' OR next_review_date <= ?1
                ORDER BY
                    CASE WHEN next_review_date = '' THEN 0 ELSE 1 END ASC,
                    next_review_date ASC,
                    ease_level ASC,
                    saved_at_epoch DESC,
                    id DESC
                LIMIT ?2
                "#,
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map(params![&today, clamped_limit], |row| {
                map_word_row(row, &today, &yesterday)
            })
            .map_err(db_error)?;
        let items = collect_rows(rows)?;

        Ok(DueReviewPayload {
            items,
            due_count: u64::try_from(due_count_i64).unwrap_or(0),
        })
    }

    /// Updates SM-2 Lite spacing interval and ease level for card `id` after a review rating.
    pub fn submit_word_review(
        &self,
        id: i64,
        rating: ReviewRating,
    ) -> Result<WordEntry, GlissError> {
        if id <= 0 {
            return Err(GlissError::new(
                ErrorCode::InvalidInput,
                format!("Word id {id} is not valid."),
            ));
        }

        let conn = self.lock_conn();
        let (today, yesterday, epoch) = query_local_clock(&conn)?;

        let current_ease: u8 = conn
            .query_row(
                "SELECT ease_level FROM saved_words WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .map_err(|err| match err {
                rusqlite::Error::QueryReturnedNoRows => {
                    GlissError::new(ErrorCode::NotFound, format!("Word id {id} was not found."))
                }
                other => db_error(other),
            })?;

        let (next_ease, interval_days) = compute_next_srs_state(current_ease, rating);
        let next_review_date: String = if interval_days <= 0 {
            today.clone()
        } else {
            let modifier = format!("+{interval_days} days");
            conn.query_row("SELECT date(?1, ?2)", params![&today, modifier], |row| {
                row.get(0)
            })
            .map_err(db_error)?
        };

        conn.query_row(
            r#"
            UPDATE saved_words
            SET review_count = review_count + 1,
                ease_level = ?2,
                next_review_date = ?3,
                last_reviewed_epoch = ?4
            WHERE id = ?1
            RETURNING id, term, phonetic, part_of_speech, meaning, saved_date, source_lang, target_lang, review_count, ease_level, next_review_date, last_reviewed_epoch, example_sentence, notes, tags
            "#,
            params![id, next_ease, next_review_date, epoch],
            |row| map_word_row(row, &today, &yesterday),
        )
        .map_err(db_error)
    }

    /// Computes local study pulse metrics (`saved_today` and consecutive local-date streak).
    pub fn query_study_pulse(&self) -> Result<StudyPulse, GlissError> {
        let conn = self.lock_conn();
        let (today, _, _) = query_local_clock(&conn)?;

        let saved_today_i64: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM saved_words WHERE saved_date = ?1",
                params![&today],
                |row| row.get(0),
            )
            .map_err(db_error)?;

        let mut stmt = conn
            .prepare(
                r#"
                SELECT saved_date AS d FROM saved_words WHERE saved_date <> ''
                UNION
                SELECT date(last_reviewed_epoch, 'unixepoch', 'localtime') AS d
                FROM saved_words
                WHERE last_reviewed_epoch > 0
                ORDER BY d DESC
                "#,
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(db_error)?;
        let mut active_dates = Vec::new();
        for row in rows {
            active_dates.push(row.map_err(db_error)?);
        }

        Ok(StudyPulse {
            saved_today: u64::try_from(saved_today_i64).unwrap_or(0),
            streak_days: compute_streak_days(&today, &active_dates),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sm2_lite_scheduler_computes_deterministic_intervals_and_updates_due_queue() {
        assert_eq!(compute_next_srs_state(0, ReviewRating::Again), (0, 0));
        assert_eq!(compute_next_srs_state(4, ReviewRating::Again), (0, 0));
        assert_eq!(compute_next_srs_state(0, ReviewRating::Good), (1, 1));
        assert_eq!(compute_next_srs_state(1, ReviewRating::Good), (2, 3));
        assert_eq!(compute_next_srs_state(5, ReviewRating::Good), (5, 60));
        assert_eq!(compute_next_srs_state(0, ReviewRating::Easy), (2, 7));

        let db = WordbookDb::open_in_memory().expect("open");
        assert_eq!(
            db.submit_word_review(0, ReviewRating::Good)
                .expect_err("id 0 rejected")
                .code,
            ErrorCode::InvalidInput
        );
        assert_eq!(
            db.submit_word_review(999, ReviewRating::Good)
                .expect_err("missing id rejected")
                .code,
            ErrorCode::NotFound
        );

        let a = db
            .save_word("caveat", "peringatan", None, None)
            .expect("save a");
        let b = db
            .save_word("ephemeral", "sementara", None, None)
            .expect("save b");

        let due = db.get_due_review_cards(20).expect("due");
        assert_eq!(due.due_count, 2);
        assert_eq!(due.items.len(), 2);

        let reviewed_a = db
            .submit_word_review(a.id, ReviewRating::Good)
            .expect("good");
        assert_eq!(reviewed_a.review_count, 1);
        assert_eq!(reviewed_a.ease_level, 1);
        assert!(reviewed_a.last_reviewed_epoch > 0);
        assert!(!reviewed_a.next_review_date.is_empty());

        // After Good, `a` is scheduled tomorrow so only `b` remains due today.
        let due_after = db.get_due_review_cards(20).expect("due after");
        assert_eq!(due_after.due_count, 1);
        assert_eq!(due_after.items[0].id, b.id);

        // `Again` keeps `b` due today (ease reset to 0).
        let again_b = db
            .submit_word_review(b.id, ReviewRating::Again)
            .expect("again");
        assert_eq!(again_b.ease_level, 0);
        assert_eq!(db.get_due_review_cards(20).expect("due").due_count, 1);
    }

    #[test]
    fn streak_days_and_study_pulse_compute_across_month_boundaries() {
        assert_eq!(
            compute_streak_days(
                "2026-12-02",
                &[
                    "2026-12-02".to_owned(),
                    "2026-12-01".to_owned(),
                    "2026-11-30".to_owned(),
                    "2026-11-28".to_owned(),
                ]
            ),
            3
        );
        assert_eq!(
            compute_streak_days("2026-12-02", &["2026-11-29".to_owned()]),
            0
        );
        assert_eq!(compute_streak_days("bad-date", &[]), 0);

        let db = WordbookDb::open_in_memory().expect("open");
        let empty = db.query_study_pulse().expect("empty pulse");
        assert_eq!(empty.saved_today, 0);
        assert_eq!(empty.streak_days, 0);

        db.save_word("resilient", "tangguh", None, None)
            .expect("save 1");
        db.save_word("concise", "ringkas", None, None)
            .expect("save 2");
        let pulse = db.query_study_pulse().expect("pulse");
        assert_eq!(pulse.saved_today, 2);
        assert_eq!(pulse.streak_days, 1);
    }
}
