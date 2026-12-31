import { useState, useEffect } from "react";
import type { FormEvent } from "react";
import { api, setToken } from "../api";
import Button from "../components/Button";

export default function Auth({ onLogin }: { onLogin: () => Promise<void> }) {
  const reset = new URLSearchParams(location.hash.slice(1)).get("reset");
  const [mode, setMode] = useState(reset ? "reset" : "login"),
    [email, setEmail] = useState(""),
    [password, setPassword] = useState(""),
    [error, setError] = useState(""),
    [busy, setBusy] = useState(false);
  const [access, setAccess] = useState({
    signup_enabled: false,
    password_reset_enabled: false,
  });
  useEffect(() => {
    api("/api/security/status")
      .then(setAccess)
      .catch(() => {});
  }, []);
  async function submit(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      if (mode === "forgot") {
        await api("/api/password/forgot", "POST", { email });
        setError("If eligible, a reset email will be sent.");
        return;
      }
      if (mode === "reset") {
        await api("/api/password/reset", "POST", { token: reset, password });
        history.replaceState({}, "", location.pathname);
        setMode("login");
        setError("Password updated. Sign in.");
        return;
      }
      const v = await api(
        "/api/" + (mode === "login" ? "login" : "register"),
        "POST",
        { email, password },
      );
      setToken(v.token);
      await onLogin();
    } catch (e) {
      setError(String(e instanceof Error ? e.message : e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="landing">
      <div className="brand large">
        3<span>apes</span>
        <sup>RC</sup>
      </div>
      <div className="hero">
        <h1>
          AI, with privacy
          <br />
          at its core.
        </h1>
        <p>
          3apes is designed to route requests to AI models running in
          hardware-protected environments. This is an acceptance-test build. The
          secure browser mode requires local quote and release verification
          before sending account information.
        </p>
        <div className="notice">
          Acceptance testing only. Never submit sensitive information or real
          funds.
        </div>
      </div>
      <form className="auth panel" onSubmit={submit}>
        <h2>
          {mode === "register"
            ? "Create account"
            : mode === "forgot"
              ? "Recover password"
              : mode === "reset"
                ? "Choose a new password"
                : "Welcome back"}
        </h2>
        {mode !== "reset" && (
          <label>
            Email
            <input
              type="email"
              autoComplete="email"
              required
              value={email}
              onChange={(e) => setEmail(e.target.value)}
            />
          </label>
        )}
        {mode !== "forgot" && (
          <label>
            Password
            <input
              type="password"
              minLength={12}
              autoComplete={
                mode === "login" ? "current-password" : "new-password"
              }
              required
              value={password}
              onChange={(e) => setPassword(e.target.value)}
            />
          </label>
        )}
        <button disabled={busy} className="primary">
          {busy
            ? "Working…"
            : mode === "forgot"
              ? "Send reset email"
              : mode === "reset"
                ? "Reset password"
                : mode === "register"
                  ? "Create account"
                  : "Sign in"}
        </button>
        <div className="formlinks">
          {(mode !== "login" || access.signup_enabled) && (
            <Button
              onClick={() => {
                setMode(mode === "login" ? "register" : "login");
                setError("");
              }}
            >
              {mode === "login" ? "Create account" : "Back to sign in"}
            </Button>
          )}
          {mode === "login" && access.password_reset_enabled && (
            <Button
              onClick={() => {
                setMode("forgot");
                setError("");
              }}
            >
              Forgot password?
            </Button>
          )}
        </div>
        {error && (
          <p role="status" className="notice">
            {error}
          </p>
        )}
      </form>
    </div>
  );
}
