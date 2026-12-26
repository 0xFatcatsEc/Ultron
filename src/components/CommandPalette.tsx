import { useEffect, useMemo, useRef, useState } from "react";
import {
  CircleHelp,
  Command,
  Cpu,
  FileText,
  Info,
  Save,
  Search,
  SunMoon,
  Trash2,
  X,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { filterShellCommands, SHELL_COMMANDS } from "../lib/commands";

const COMMAND_ICONS: Record<string, LucideIcon> = {
  "/status": Cpu,
  "/open": FileText,
  "/save": Save,
  "/theme": SunMoon,
  "/help": CircleHelp,
  "/about": Info,
  "/clear": Trash2,
};

interface CommandPaletteProps {
  onClose: () => void;
  onSelect: (command: string) => void;
}

export function CommandPalette({ onClose, onSelect }: CommandPaletteProps) {
  const [query, setQuery] = useState("");
  const [activeIndex, setActiveIndex] = useState(0);
  const dialogRef = useRef<HTMLDialogElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const filtered = useMemo(() => filterShellCommands(query), [query]);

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
    inputRef.current?.focus();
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

  useEffect(() => {
    setActiveIndex(0);
  }, [query]);

  useEffect(() => {
    const item = filtered[activeIndex];
    if (item) {
      const option = document.getElementById(`palette-option-${item.command.slice(1)}`);
      option?.scrollIntoView?.({ block: "nearest" });
    }
  }, [activeIndex, filtered]);

  const choose = (command: string | undefined) => {
    if (command) {
      onSelect(command);
    }
  };

  return (
    <dialog
      ref={dialogRef}
      className="dialog palette"
      aria-label="Command palette"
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
      <div className="palette__search">
        <Search size={20} aria-hidden="true" />
        <input
          ref={inputRef}
          className="palette__input"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "ArrowDown") {
              event.preventDefault();
              setActiveIndex((previous) =>
                filtered.length ? (previous + 1) % filtered.length : 0,
              );
            } else if (event.key === "ArrowUp") {
              event.preventDefault();
              setActiveIndex((previous) =>
                filtered.length ? (previous - 1 + filtered.length) % filtered.length : 0,
              );
            } else if (event.key === "Enter") {
              event.preventDefault();
              choose(filtered[activeIndex]?.command);
            }
          }}
          placeholder="Search commands…"
          aria-label="Search shell commands"
          role="combobox"
          aria-expanded="true"
          aria-controls="palette-list"
          aria-autocomplete="list"
          aria-activedescendant={
            filtered[activeIndex] ? `palette-option-${filtered[activeIndex].command.slice(1)}` : undefined
          }
          autoComplete="off"
          spellCheck={false}
        />
        <button
          type="button"
          className="icon-button icon-button--ghost"
          aria-label="Close command palette"
          onClick={onClose}
        >
          <X size={18} aria-hidden="true" />
        </button>
      </div>

      <div id="palette-list" className="palette__list" role="listbox" aria-label="Shell commands">
        {filtered.length === 0 ? (
          <p className="palette__empty" role="status">
            No command matches “{query.trim()}”. Try “open” or “status”.
          </p>
        ) : (
          filtered.map((item, index) => {
            const Icon = COMMAND_ICONS[item.command] ?? Command;
            return (
              <button
                key={item.command}
                id={`palette-option-${item.command.slice(1)}`}
                type="button"
                role="option"
                aria-selected={index === activeIndex}
                data-active={index === activeIndex}
                className="palette__item"
                onMouseEnter={() => setActiveIndex(index)}
                onClick={() => choose(item.command)}
              >
                <span className="palette__item-icon">
                  <Icon size={18} aria-hidden="true" />
                </span>
                <span className="palette__item-copy">
                  <span className="palette__item-label">{item.label}</span>
                  <span className="palette__item-desc">{item.description}</span>
                </span>
                <span className="palette__item-cmd">{item.command}</span>
              </button>
            );
          })
        )}
      </div>

      <div className="dialog__footer">
        <span>
          {filtered.length} of {SHELL_COMMANDS.length} shell commands
        </span>
        <span className="dialog__keys">
          <span>
            <kbd>↑</kbd> <kbd>↓</kbd> navigate
          </span>
          <span>
            <kbd>Enter</kbd> run
          </span>
          <span>
            <kbd>Esc</kbd> close
          </span>
        </span>
      </div>
    </dialog>
  );
}
