import { useEffect, useRef, useState, type ReactNode } from "react";
import { motion, AnimatePresence } from "framer-motion";
import { X } from "lucide-react";
import { cn } from "./ui";

export function Modal({
  open,
  onClose,
  title,
  children,
  wide,
}: {
  open: boolean;
  onClose: () => void;
  title: string;
  children: ReactNode;
  wide?: boolean;
}) {
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  return (
    <AnimatePresence>
      {open ? (
        <motion.div
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.12 }}
          className="fixed inset-0 z-50 flex items-start justify-center bg-black/60 pt-[10vh] backdrop-blur-[2px]"
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) onClose();
          }}
        >
          <motion.div
            initial={{ opacity: 0, y: 6, scale: 0.99 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 4, scale: 0.99 }}
            transition={{ duration: 0.14 }}
            className={cn(
              "w-[min(560px,92vw)] overflow-hidden rounded-[14px] border border-line2 bg-raised shadow-2xl",
              wide && "w-[min(720px,94vw)]",
            )}
          >
            <div className="flex h-11 items-center justify-between border-b border-line px-4">
              <h2 className="text-[13px] font-semibold text-fg">{title}</h2>
              <button
                type="button"
                onClick={onClose}
                aria-label="Close"
                className="inline-flex h-7 w-7 items-center justify-center rounded-md text-dim hover:bg-surface hover:text-fg"
              >
                <X size={15} />
              </button>
            </div>
            <div className="max-h-[70vh] overflow-y-auto">{children}</div>
          </motion.div>
        </motion.div>
      ) : null}
    </AnimatePresence>
  );
}

export function ConfirmInline({
  open,
  text,
  confirmLabel = "Confirm",
  danger,
  busy,
  onCancel,
  onConfirm,
}: {
  open: boolean;
  text: string;
  confirmLabel?: string;
  danger?: boolean;
  busy?: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  return (
    <AnimatePresence>
      {open ? (
        <motion.div
          initial={{ opacity: 0, height: 0 }}
          animate={{ opacity: 1, height: "auto" }}
          exit={{ opacity: 0, height: 0 }}
          transition={{ duration: 0.15 }}
          className="overflow-hidden"
        >
          <div className="mt-2 flex items-center gap-2 rounded-[10px] border border-line2 bg-surface px-3 py-2">
            <p className="min-w-0 flex-1 text-[12px] leading-snug text-dim">{text}</p>
            <button
              type="button"
              onClick={onCancel}
              className="h-7 shrink-0 rounded-md px-2 text-[12px] text-dim hover:bg-surface2 hover:text-fg"
            >
              Cancel
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={onConfirm}
              className={cn(
                "h-7 shrink-0 rounded-md px-2.5 text-[12px] font-medium text-white disabled:opacity-50",
                danger ? "bg-danger" : "bg-accent",
              )}
            >
              {confirmLabel}
            </button>
          </div>
        </motion.div>
      ) : null}
    </AnimatePresence>
  );
}

// Fixed-height reveal used for drawers/panels.
export function useClickOutside<T extends HTMLElement>(onOutside: () => void) {
  const ref = useRef<T | null>(null);
  useEffect(() => {
    const handler = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onOutside();
    };
    document.addEventListener("mousedown", handler);
    return () => document.removeEventListener("mousedown", handler);
  }, [onOutside]);
  return ref;
}

export function useStateRef<T>(initial: T) {
  return useState<T>(initial);
}
