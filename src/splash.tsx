import React, { useEffect, useState } from "react";
import ReactDOM from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import "./styles/theme.css";

const SplashScreen: React.FC = () => {
  const [visible, setVisible] = useState(false);

  useEffect(() => {
    // Trigger fade-in on next frame so CSS transition runs over 300ms
    const rafId = requestAnimationFrame(() => {
      setVisible(true);
    });

    // Begin 300ms fade-out at 2700ms so total splash duration is ~3000ms
    const fadeOutTimer = window.setTimeout(() => {
      setVisible(false);
    }, 700);

    // Swap to main window after the 300ms fade-out completes
    const doneTimer = window.setTimeout(() => {
      void invoke("complete_splash");
    }, 1000);

    return () => {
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
          Ready for launch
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