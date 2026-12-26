import { useEffect, useRef, useState } from "react";
import { KeyRound, LoaderCircle, Pencil, Plus, Trash2, X } from "lucide-react";
import {
  createLocalId,
  PROVIDER_DEFAULTS,
  providerKindLabel,
  type ProviderConfig,
  type ProviderKind,
  type ProviderSettings,
  type SaveProviderInput,
} from "../lib/chat";
import {
  runShell,
  ShellBridgeError,
  toShellBridgeError,
  type BridgeState,
} from "../lib/shell";

interface ProviderDialogProps {
  settings: ProviderSettings;
  bridge: BridgeState;
  onClose: () => void;
  onSettingsChange: (settings: ProviderSettings) => void;
}

interface FormState {
  name: string;
  kind: ProviderKind;
  baseUrl: string;
  model: string;
  apiKey: string;
}

function emptyForm(): FormState {
  return {
    name: "",
    kind: "ollama",
    baseUrl: PROVIDER_DEFAULTS.ollama.baseUrl,
    model: PROVIDER_DEFAULTS.ollama.model,
    apiKey: "",
  };
}

export function ProviderDialog({
  settings,
  bridge,
  onClose,
  onSettingsChange,
}: ProviderDialogProps) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  const [form, setForm] = useState<FormState>(emptyForm);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [formOpen, setFormOpen] = useState(() => settings.providers.length === 0);
  const [saving, setSaving] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) {
      return;
    }
    if (typeof dialog.showModal === "function") {
      if (!dialog.open) {
        dialog.showModal();
      }
    } else {
      dialog.setAttribute("open", "");
    }
    closeRef.current?.focus();
    return () => {
      if (dialog.open) {
        if (typeof dialog.close === "function") {
          dialog.close();
        } else {
          dialog.removeAttribute("open");
        }
      }
    };
  }, []);

  const bridgeReady = bridge === "online";

  const startAdd = () => {
    setEditingId(null);
    setForm(emptyForm());
    setError(null);
    setNotice(null);
    setFormOpen(true);
  };

  const startEdit = (provider: ProviderConfig) => {
    setEditingId(provider.id);
    setForm({
      name: provider.name,
      kind: provider.kind,
      baseUrl: provider.baseUrl,
      model: provider.model,
      apiKey: "",
    });
    setError(null);
    setNotice(null);
    setFormOpen(true);
  };

  const cancelForm = () => {
    setEditingId(null);
    setForm(emptyForm());
    setError(null);
    setFormOpen(false);
  };

  const changeKind = (kind: ProviderKind) => {
    setForm((previous) => ({
      ...previous,
      kind,
      baseUrl:
        previous.baseUrl === PROVIDER_DEFAULTS[previous.kind].baseUrl ||
        !previous.baseUrl.trim()
          ? PROVIDER_DEFAULTS[kind].baseUrl
          : previous.baseUrl,
      model:
        previous.model === PROVIDER_DEFAULTS[previous.kind].model || !previous.model.trim()
          ? PROVIDER_DEFAULTS[kind].model
          : previous.model,
      apiKey: kind === "ollama" ? "" : previous.apiKey,
    }));
  };

  const handleError = (cause: unknown) => {
    const bridgeError = toShellBridgeError(cause);
    if (bridgeError.code === "bridge-unavailable") {
      setError("Providers are configured inside the desktop app.");
      return;
    }
    setError(bridgeError.message);
  };

  const saveProvider = async () => {
    if (saving) {
      return;
    }
    const name = form.name.trim();
    const baseUrl = form.baseUrl.trim();
    const model = form.model.trim();
    const apiKey = form.apiKey.trim();
    if (!name || !baseUrl || !model) {
      setError("Name, base URL and model are required.");
      return;
    }
    if (!bridgeReady) {
      setError("Providers are configured inside the desktop app.");
      return;
    }
    setSaving(true);
    setError(null);
    setNotice(null);
    try {
      const provider: SaveProviderInput = {
        id: editingId ?? createLocalId("prov", settings.providers.map((item) => item.id)),
        name,
        kind: form.kind,
        baseUrl,
        model,
        apiKey: apiKey ? apiKey : null,
      };
      const response = await runShell({ kind: "saveProvider", provider });
      if (response.kind !== "providerSaved") {
        throw new ShellBridgeError(
          "invalid-response",
          "The desktop bridge returned an unexpected response.",
        );
      }
      onSettingsChange(response.settings);
      setNotice(editingId ? `Updated ${name}.` : `Added ${name}.`);
      setEditingId(null);
      setForm(emptyForm());
      setFormOpen(false);
    } catch (cause) {
      handleError(cause);
    } finally {
      setSaving(false);
    }
  };

  const activateProvider = async (id: string) => {
    if (!bridgeReady || busyId) {
      return;
    }
    setBusyId(id);
    setError(null);
    setNotice(null);
    try {
      const response = await runShell({ kind: "setActiveProvider", id });
      if (response.kind !== "activeProviderSet") {
        throw new ShellBridgeError(
          "invalid-response",
          "The desktop bridge returned an unexpected response.",
        );
      }
      onSettingsChange(response.settings);
    } catch (cause) {
      handleError(cause);
    } finally {
      setBusyId(null);
    }
  };

  const removeProvider = async (provider: ProviderConfig) => {
    if (!bridgeReady || busyId) {
      return;
    }
    if (typeof window.confirm === "function" && !window.confirm(`Delete provider “${provider.name}”?`)) {
      return;
    }
    setBusyId(provider.id);
    setError(null);
    setNotice(null);
    try {
      const response = await runShell({ kind: "deleteProvider", id: provider.id });
      if (response.kind !== "providerDeleted") {
        throw new ShellBridgeError(
          "invalid-response",
          "The desktop bridge returned an unexpected response.",
        );
      }
      onSettingsChange(response.settings);
      if (editingId === provider.id) {
        cancelForm();
      }
      setNotice(`Deleted ${provider.name}.`);
    } catch (cause) {
      handleError(cause);
    } finally {
      setBusyId(null);
    }
  };

  return (
    <dialog
      ref={dialogRef}
      className="dialog providers"
      aria-labelledby="providers-title"
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) {
          onClose();
        }
      }}
    >
      <div className="about__top">
        <div className="providers__heading">
          <h2 id="providers-title">Model providers</h2>
          <p className="about__version">
            {settings.providers.length === 0
              ? "No providers configured"
              : `${settings.providers.length} configured · ${
                  settings.activeProviderId ? "1 active" : "none active"
                }`}
          </p>
        </div>
        <button
          ref={closeRef}
          type="button"
          className="icon-button icon-button--ghost about__close"
          aria-label="Close providers dialog"
          onClick={onClose}
        >
          <X size={18} aria-hidden="true" />
        </button>
      </div>

      {!bridgeReady ? (
        <p className="providers__notice" role="status">
          Providers are configured inside the desktop app. This browser preview cannot reach the
          OS keychain or save settings.
        </p>
      ) : null}

      {settings.providers.length === 0 ? (
        <p className="about__body">
          Connect a local Ollama server or any OpenAI-compatible endpoint. API keys go to your OS
          keychain and never to the settings file.
        </p>
      ) : (
        <ul className="providers__list">
          {settings.providers.map((provider) => {
            const active = settings.activeProviderId === provider.id;
            const working = busyId === provider.id;
            return (
              <li
                key={provider.id}
                className={`provider-item${active ? " provider-item--active" : ""}`}
              >
                <div className="provider-item__copy">
                  <p className="provider-item__name">
                    {provider.name}
                    {active ? <span className="tag tag--accent">Active</span> : null}
                  </p>
                  <p className="provider-item__meta">
                    {providerKindLabel(provider.kind)} · {provider.model}
                  </p>
                  <p className="provider-item__url">{provider.baseUrl}</p>
                  <p className="provider-item__key">
                    <KeyRound size={13} aria-hidden="true" />
                    {provider.kind === "ollama"
                      ? "No key needed"
                      : provider.hasKey
                        ? "Key in keychain"
                        : "No key saved"}
                  </p>
                </div>
                <div className="provider-item__actions">
                  {!active ? (
                    <button
                      type="button"
                      className="button button--primary provider-item__button"
                      onClick={() => void activateProvider(provider.id)}
                      disabled={!bridgeReady || busyId !== null}
                    >
                      {working ? (
                        <LoaderCircle className="spin" size={14} aria-hidden="true" />
                      ) : null}
                      Use this provider
                    </button>
                  ) : null}
                  <div className="provider-item__row">
                    <button
                      type="button"
                      className="quick-button"
                      onClick={() => startEdit(provider)}
                      disabled={busyId !== null}
                    >
                      <Pencil size={14} aria-hidden="true" />
                      Edit
                    </button>
                    <button
                      type="button"
                      className="quick-button quick-button--danger"
                      onClick={() => void removeProvider(provider)}
                      disabled={!bridgeReady || busyId !== null}
                    >
                      <Trash2 size={14} aria-hidden="true" />
                      Delete
                    </button>
                  </div>
                </div>
              </li>
            );
          })}
        </ul>
      )}

      {error ? (
        <p className="providers__error" role="alert">
          {error}
        </p>
      ) : null}
      {notice ? (
        <p className="providers__success" role="status">
          {notice}
        </p>
      ) : null}

      {formOpen ? (
        <form
          className="provider-form"
          onSubmit={(event) => {
            event.preventDefault();
            void saveProvider();
          }}
        >
          <h3 className="provider-form__title">
            {editingId ? "Edit provider" : "Add a provider"}
          </h3>
          <label className="field">
            <span className="field__label">Name</span>
            <input
              className="field__input"
              value={form.name}
              onChange={(event) =>
                setForm((previous) => ({ ...previous, name: event.target.value }))
              }
              placeholder="Local Ollama"
              autoComplete="off"
              required
            />
          </label>
          <label className="field">
            <span className="field__label">Kind</span>
            <select
              className="field__input"
              value={form.kind}
              onChange={(event) => changeKind(event.target.value as ProviderKind)}
            >
              <option value="ollama">Ollama</option>
              <option value="openAiCompatible">OpenAI-compatible</option>
            </select>
          </label>
          <label className="field">
            <span className="field__label">Base URL</span>
            <input
              className="field__input"
              value={form.baseUrl}
              onChange={(event) =>
                setForm((previous) => ({ ...previous, baseUrl: event.target.value }))
              }
              placeholder={PROVIDER_DEFAULTS[form.kind].baseUrl}
              autoComplete="off"
              spellCheck={false}
              required
            />
          </label>
          <label className="field">
            <span className="field__label">Model</span>
            <input
              className="field__input"
              value={form.model}
              onChange={(event) =>
                setForm((previous) => ({ ...previous, model: event.target.value }))
              }
              placeholder={PROVIDER_DEFAULTS[form.kind].model}
              autoComplete="off"
              spellCheck={false}
              required
            />
          </label>
          {form.kind === "openAiCompatible" ? (
            <label className="field">
              <span className="field__label">
                API key{editingId ? " (leave blank to keep the saved key)" : ""}
              </span>
              <input
                className="field__input"
                type="password"
                value={form.apiKey}
                onChange={(event) =>
                  setForm((previous) => ({ ...previous, apiKey: event.target.value }))
                }
                placeholder={editingId ? "Unchanged" : "sk-…"}
                autoComplete="new-password"
              />
              <span className="field__help">Stored in your OS keychain, never in app files.</span>
            </label>
          ) : (
            <p className="field__help">Ollama runs locally and needs no API key.</p>
          )}
          <div className="provider-form__actions">
            <button
              type="button"
              className="button"
              onClick={cancelForm}
              disabled={saving}
            >
              Cancel
            </button>
            <button
              type="submit"
              className="button button--primary"
              disabled={saving || !bridgeReady}
            >
              {saving ? <LoaderCircle className="spin" size={14} aria-hidden="true" /> : null}
              {editingId ? "Save changes" : "Add provider"}
            </button>
          </div>
        </form>
      ) : (
        <div className="about__actions providers__actions">
          <button type="button" className="button button--primary" onClick={startAdd}>
            <Plus size={15} aria-hidden="true" />
            Add provider
          </button>
        </div>
      )}
    </dialog>
  );
}
