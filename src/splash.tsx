import React, { useEffect, useState } from "react";
import ReactDOM from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import "./styles/theme.css";

interface HealthStatus {
  backend_ok: boolean;
  llm_reachable: boolean;
  endpoint: string;
  detail: string;
}

const DEFAULT_LLM_ENDPOINT = "http://127.0.0.1:11434/v1/chat/completions";

const SplashScreen: React.FC = () => {
  const [visible, setVisible] = useState(false);
  const [statusText, setStatusText] = useState("Checking backend & LLM...");

  useEffect(() => {
    let cancelled = false;

    const rafId = requestAnimationFrame(() => {
      setVisible(true);
    });

    void invoke<HealthStatus>("check_health", {
      endpointUrl: DEFAULT_LLM_ENDPOINT,
    })
      .then((res) => {
        if (cancelled) return;
        setStatusText(
          res.llm_reachable
            ? "Ready for launch · LLM online"
            : "Ready for launch · LLM offline"
        );
      })
      .catch(() => {
        if (cancelled) return;
        setStatusText("Ready for launch");
      });

    const fadeOutTimer = window.setTimeout(() => {
      setVisible(false);
    }, 2700);

    const doneTimer = window.setTimeout(() => {
      void invoke("complete_splash");
    }, 3000);

    return () => {
      cancelled = true;
      cancelAnimationFrame(rafId);
      window.clearTimeout(fadeOutTimer);
      window.clearTimeout(doneTimer);
    };
  }, []);

  return (
    <div
      data-theme="xct-sage"
      style={{
        width: "100vw",
        height: "100vh",
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        background: "var(--bar-bg)",
        color: "var(--bar-fg)",
        fontFamily: "var(--font-mono)",
        border: "2px solid var(--badge-bg)",
        opacity: visible ? 1 : 0,
        transition: "opacity 300ms ease-in-out",
        userSelect: "none",
      }}
    >
      <div style={{ textAlign: "center", padding: "0 16px" }}>
        <div
          style={{
            fontSize: "15px",
            fontWeight: 700,
            letterSpacing: "0.06em",
            color: "var(--badge-bg)",
            marginBottom: "4px",
          }}
        >
          eXeCuTe
        </div>
        <div
          style={{
            fontSize: "12.5px",
            color: "var(--bar-fg)",
          }}
        >
          {statusText}
        </div>
      </div>
    </div>
  );
};

ReactDOM.createRoot(document.getElementById("splash-root")!).render(
  <React.StrictMode>
    <SplashScreen />
  </React.StrictMode>
);