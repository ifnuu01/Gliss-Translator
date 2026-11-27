import type { Component } from "solid-js";

export interface BrandMarkProps {
  size?: number;
  withTile?: boolean;
  class?: string;
  title?: string;
}

export const FOLDED_MONOLITH_G_PATH =
  "M6.5 3H19.5L16.7 6.2H7.8L5.8 8.5V15.5L7.8 17.8H16.2V13.6H11.6L13.8 10.6H19.5V19.2L17.2 21H6.5L2.8 16.8V7.2L6.5 3Z";

export const BrandMark: Component<BrandMarkProps> = (props) => {
  const sizePx = () => props.size ?? 19;
  const isAccessibleImage = () => Boolean(props.title);

  return props.withTile ? (
    <svg
      width={sizePx()}
      height={sizePx()}
      viewBox="0 0 64 64"
      fill="none"
      class={props.class}
      role={isAccessibleImage() ? "img" : undefined}
      aria-label={props.title}
      aria-hidden={isAccessibleImage() ? undefined : "true"}
    >
      <defs>
        <linearGradient id="glossa-tile-bg" x1="8" y1="6" x2="56" y2="58" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stop-color="#2E2E2E" />
          <stop offset="55%" stop-color="#1A1A1A" />
          <stop offset="100%" stop-color="#121212" />
        </linearGradient>
      </defs>
      <rect
        x="2"
        y="2"
        width="60"
        height="60"
        rx="15"
        fill="url(#glossa-tile-bg)"
        stroke="rgba(255,255,255,0.16)"
        stroke-width="1.5"
      />
      <g transform="translate(14, 14) scale(1.5)">
        <path
          fill="#F5F5F5"
          fill-rule="evenodd"
          clip-rule="evenodd"
          d={FOLDED_MONOLITH_G_PATH}
        />
      </g>
    </svg>
  ) : (
    <svg
      width={sizePx()}
      height={sizePx()}
      viewBox="0 0 24 24"
      fill="currentColor"
      class={props.class}
      role={isAccessibleImage() ? "img" : undefined}
      aria-label={props.title}
      aria-hidden={isAccessibleImage() ? undefined : "true"}
    >
      <path
        fill-rule="evenodd"
        clip-rule="evenodd"
        d={FOLDED_MONOLITH_G_PATH}
      />
    </svg>
  );
};
