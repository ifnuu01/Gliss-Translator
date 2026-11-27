import { render } from "solid-js/web";
import "./styles/app.css";
import { App } from "./App";

const rootElement = document.getElementById("root");
if (!rootElement) {
  throw new Error("Root element #root was not found in index.html.");
}

render(() => <App />, rootElement);
