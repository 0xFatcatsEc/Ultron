import { CircleCheck, Cpu, FileText, Info, TriangleAlert } from "lucide-react";
import { excerpt, formatBytes, formatClock, formatModified } from "../lib/format";
import type { StreamEntry } from "../lib/transcript";

export function StreamEntryView({ entry }: { entry: StreamEntry }) {
  if (entry.role === "user") {
    return (
      <li className="turn turn--user">
        <div className="turn__meta">
          <span className="turn__role">You</span>
          <time className="turn__time" dateTime={entry.at}>
            {formatClock(entry.at)}
          </time>
        </div>
        <div className="turn__body">
          <div className="user-echo">{entry.text}</div>
        </div>
      </li>
    );
  }

  if (entry.kind === "status") {
    const status = entry.status;
    return (
      <li className="turn turn--ultron">
        <div className="turn__meta">
          <span className="turn__role">Ultron</span>
          <time className="turn__time" dateTime={entry.at}>
            {formatClock(entry.at)}
          </time>
        </div>
        <div className="turn__body">
          <article className="card">
            <div className="card__head">
              <span className="card__icon">
                <Cpu size={18} aria-hidden="true" />
              </span>
              <div className="card__titles">
                <h3 className="card__title">Runtime check</h3>
                <p className="card__subtitle">Live facts read by the Rust bridge on this machine.</p>
              </div>
              <span className="tag tag--accent">Live</span>
            </div>
            <dl className="facts">
              <div className="fact">
                <dt>Host</dt>
                <dd>{status.hostname}</dd>
              </div>
              <div className="fact">
                <dt>System</dt>
                <dd>{status.osName}</dd>
              </div>
              <div className="fact">
                <dt>Kernel / arch</dt>
                <dd>
                  {status.os} · {status.arch}
                </dd>
              </div>
              <div className="fact">
                <dt>App</dt>
                <dd>
                  {status.appName} {status.appVersion}
                </dd>
              </div>
              <div className="fact">
                <dt>Bridge</dt>
                <dd>Tauri {status.tauriVersion}</dd>
              </div>
              <div className="fact">
                <dt>Logical CPUs</dt>
                <dd>{status.logicalCpus}</dd>
              </div>
              <div className="fact">
                <dt>Process</dt>
                <dd>PID {status.pid}</dd>
              </div>
              <div className="fact">
                <dt>Transport</dt>
                <dd>Rust IPC · local</dd>
              </div>
            </dl>
          </article>
        </div>
      </li>
    );
  }

  if (entry.kind === "note") {
    const note = entry.note;
    return (
      <li className="turn turn--ultron">
        <div className="turn__meta">
          <span className="turn__role">Ultron</span>
          <time className="turn__time" dateTime={entry.at}>
            {formatClock(entry.at)}
          </time>
        </div>
        <div className="turn__body">
          <article className="card">
            <div className="card__head">
              <span className="card__icon">
                <FileText size={18} aria-hidden="true" />
              </span>
              <div className="card__titles">
                <h3 className="card__title">{note.name}</h3>
                <p className="card__subtitle">
                  {note.extension.toUpperCase()} · {formatBytes(note.sizeBytes)} · Modified{" "}
                  {formatModified(note.modifiedMs)}
                </p>
              </div>
              <span className="tag tag--success">Opened</span>
            </div>
            <pre className="note__excerpt">
              {note.content.trim() ? excerpt(note.content, 1400) : "This note is empty."}
            </pre>
            <p className="note__path">{note.path}</p>
          </article>
        </div>
      </li>
    );
  }

  if (entry.kind === "reply") {
    const meta = [entry.provider, entry.model].filter(Boolean).join(" · ");
    const pending = !entry.text && !entry.error && !entry.stopped;
    return (
      <li className="turn turn--ultron">
        <div className="turn__meta">
          <span className="turn__role">Ultron</span>
          {meta ? <span className="turn__tag">{meta}</span> : null}
          <time className="turn__time" dateTime={entry.at}>
            {formatClock(entry.at)}
          </time>
        </div>
        <div className="turn__body">
          <article
            className={`card reply-card${entry.error ? " reply-card--error" : ""}`}
            role={entry.error ? "alert" : undefined}
          >
            {entry.error ? (
              <p className="reply-card__error">
                <TriangleAlert size={16} aria-hidden="true" />
                <span>{entry.error}</span>
              </p>
            ) : null}
            {entry.text ? (
              <div className="reply-card__text">{entry.text}</div>
            ) : pending ? (
              <p className="reply-card__pending">Waiting for the model…</p>
            ) : null}
            {entry.stopped ? (
              <p className="reply-card__note">Stopped by you. Partial reply kept.</p>
            ) : null}
          </article>
        </div>
      </li>
    );
  }

  const Icon =
    entry.tone === "error" ? TriangleAlert : entry.tone === "success" ? CircleCheck : Info;

  return (
    <li className="turn turn--ultron">
      <div className="turn__meta">
        <span className="turn__role">Ultron</span>
        <time className="turn__time" dateTime={entry.at}>
          {formatClock(entry.at)}
        </time>
      </div>
      <div className="turn__body">
        <article
          className={`card message-card message-card--${entry.tone}`}
          role={entry.tone === "error" ? "alert" : undefined}
        >
          <Icon className="message-card__icon" size={18} aria-hidden="true" />
          <div>
            <h3 className="message-card__title">{entry.title}</h3>
            <p className="message-card__text">{entry.text}</p>
          </div>
        </article>
      </div>
    </li>
  );
}
