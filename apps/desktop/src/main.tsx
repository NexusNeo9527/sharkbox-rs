import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { MiniWidget } from "./components/MiniWidget";
import "./index.css";

const isWidget =
  typeof window !== "undefined" &&
  new URLSearchParams(window.location.search).get("view") === "widget";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>{isWidget ? <MiniWidget /> : <App />}</React.StrictMode>,
);
