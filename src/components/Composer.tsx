import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { ArrowUp, Camera, FileText, Image as ImageIcon, Plus, Square, X } from "lucide-react";
import type { Attachment } from "../types";

interface ComposerProps {
  generating: boolean;
  onSend: (text: string, attachments: Attachment[]) => void;
  onCancel: () => void;
}

const MAX_FILE = 2 * 1024 * 1024;
const MAX_IMAGE_DIM = 1280;

function uid(): string {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) return crypto.randomUUID();
  return Math.random().toString(36).slice(2) + Date.now().toString(36);
}

function readAsDataUrl(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(String(r.result));
    r.onerror = () => reject(r.error);
    r.readAsDataURL(file);
  });
}

/** Downscale photos so uploads stay small (phones send 5-12 MB photos). */
async function shrinkImage(file: File): Promise<{ dataUrl: string; width: number; height: number }> {
  const url = URL.createObjectURL(file);
  try {
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const i = new Image();
      i.onload = () => resolve(i);
      i.onerror = () => reject(new Error("image decode failed"));
      i.src = url;
    });
    const scale = Math.min(1, MAX_IMAGE_DIM / Math.max(img.naturalWidth, img.naturalHeight));
    const w = Math.max(1, Math.round(img.naturalWidth * scale));
    const h = Math.max(1, Math.round(img.naturalHeight * scale));
    const canvas = document.createElement("canvas");
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("no canvas");
    ctx.drawImage(img, 0, 0, w, h);
    const type = file.type === "image/png" ? "image/png" : "image/jpeg";
    return { dataUrl: canvas.toDataURL(type, 0.86), width: w, height: h };
  } finally {
    URL.revokeObjectURL(url);
  }
}

async function toAttachment(file: File): Promise<Attachment> {
  const isImage = file.type.startsWith("image/");
  if (isImage) {
    try {
      const { dataUrl } = await shrinkImage(file);
      return { id: uid(), name: file.name || "photo.jpg", kind: "image", mime: dataUrl.slice(5, dataUrl.indexOf(";")), data: dataUrl, size: file.size };
    } catch {
      const dataUrl = await readAsDataUrl(file);
      return { id: uid(), name: file.name || "photo.png", kind: "image", mime: file.type || "image/png", data: dataUrl, size: file.size };
    }
  }
  const isText = file.type.startsWith("text/") || /\.(txt|md|json|csv|log|ya?ml|xml|js|ts|tsx|jsx|py|rs|go|c|cpp|h|css|html)$/i.test(file.name);
  if (isText && file.size <= MAX_FILE) {
    const text = await file.text();
    return { id: uid(), name: file.name, kind: "text", mime: "text/plain", data: text, size: file.size };
  }
  const dataUrl = await readAsDataUrl(file);
  return { id: uid(), name: file.name, kind: "file", mime: file.type || "application/octet-stream", data: dataUrl, size: file.size };
}

export function Composer({ generating, onSend, onCancel }: ComposerProps) {
  const [text, setText] = useState("");
  const [expanded, setExpanded] = useState(false);
  const [attachments, setAttachments] = useState<Attachment[]>([]);
  const [notice, setNotice] = useState<string | null>(null);
  const [cameraOpen, setCameraOpen] = useState(false);
  const [cameraError, setCameraError] = useState<string | null>(null);
  const [flash, setFlash] = useState(false);

  const taRef = useRef<HTMLTextAreaElement>(null);
  const photoRef = useRef<HTMLInputElement>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const cameraInputRef = useRef<HTMLInputElement>(null);
  const videoRef = useRef<HTMLVideoElement>(null);
  const streamRef = useRef<MediaStream | null>(null);

  const canSend = (text.trim().length > 0 || attachments.length > 0) && !generating;

  // Auto-grow the textarea (pill → taller pill), capped.
  useLayoutEffect(() => {
    const ta = taRef.current;
    if (!ta) return;
    ta.style.height = "auto";
    ta.style.height = `${Math.min(ta.scrollHeight, 108)}px`;
  }, [text]);

  const stopCamera = () => {
    streamRef.current?.getTracks().forEach((t) => t.stop());
    streamRef.current = null;
    setCameraOpen(false);
  };

  useEffect(() => () => stopCamera(), []);

  const openCamera = async () => {
    setNotice(null);
    setExpanded(false);
    setCameraError(null);
    const hasLive =
      typeof navigator !== "undefined" &&
      !!navigator.mediaDevices &&
      typeof navigator.mediaDevices.getUserMedia === "function" &&
      (window.isSecureContext || location.hostname === "localhost" || location.hostname === "127.0.0.1");

    if (!hasLive) {
      // Phones on plain http (Tailscale IP): use the native camera app instead.
      cameraInputRef.current?.click();
      return;
    }
    try {
      const stream = await navigator.mediaDevices.getUserMedia({
        video: { facingMode: { ideal: "environment" }, width: { ideal: 1280 } },
        audio: false,
      });
      streamRef.current = stream;
      setCameraOpen(true);
      // Wait a tick for the <video> to mount.
      requestAnimationFrame(() => {
        if (videoRef.current) {
          videoRef.current.srcObject = stream;
          void videoRef.current.play().catch(() => {});
        }
      });
    } catch (e) {
      setCameraError(e instanceof Error ? e.message : "Camera unavailable");
      cameraInputRef.current?.click();
    }
  };

  const snap = async () => {
    const video = videoRef.current;
    if (!video || !video.videoWidth) return;
    const canvas = document.createElement("canvas");
    canvas.width = video.videoWidth;
    canvas.height = video.videoHeight;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.drawImage(video, 0, 0);
    const dataUrl = canvas.toDataURL("image/jpeg", 0.86);
    const id = uid();
    setFlash(true);
    window.setTimeout(() => setFlash(false), 180);
    setAttachments((a) => [
      ...a,
      { id, name: `camera-${new Date().toISOString().slice(11, 19).replace(/:/g, "")}.jpg`, kind: "image", mime: "image/jpeg", data: dataUrl, size: Math.round(dataUrl.length * 0.75) },
    ]);
    stopCamera();
  };

  const addFiles = async (files: FileList | File[] | null) => {
    if (!files) return;
    const list = Array.from(files).slice(0, 6);
    const added: Attachment[] = [];
    for (const f of list) {
      try {
        added.push(await toAttachment(f));
      } catch {
        setNotice(`Couldn't read ${f.name}`);
      }
    }
    if (added.length) setAttachments((a) => [...a, ...added].slice(0, 8));
    setExpanded(false);
  };

  const submit = () => {
    if (!canSend) return;
    onSend(text.trim(), attachments);
    setText("");
    setAttachments([]);
    setExpanded(false);
    requestAnimationFrame(() => taRef.current?.focus());
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      submit();
    }
  };

  const expandedCls = expanded ? "is-expanded" : "";

  return (
    <div className={`composer-wrap ${expandedCls}`}>
      {notice && (
        <div className="notice" role="status">
          {notice}
          <button type="button" onClick={() => setNotice(null)} aria-label="Dismiss">
            <X size={12} />
          </button>
        </div>
      )}

      {attachments.length > 0 && (
        <div className="att-preview" aria-label="Attachments">
          {attachments.map((a) => (
            <div className="att-chip" key={a.id}>
              {a.kind === "image" ? (
                <img src={a.data} alt={a.name} />
              ) : (
                <FileText size={15} />
              )}
              <span className="att-name">{a.name}</span>
              <button
                type="button"
                className="att-x"
                onClick={() => setAttachments((list) => list.filter((x) => x.id !== a.id))}
                aria-label={`Remove ${a.name}`}
              >
                <X size={11} />
              </button>
            </div>
          ))}
        </div>
      )}

      <div className={`composer ${expandedCls}`}>
        <div className="composer-row">
          <button
            type="button"
            className={`plus ${expanded ? "is-open" : ""}`}
            onClick={() => setExpanded((v) => !v)}
            aria-expanded={expanded}
            aria-label={expanded ? "Close attachments" : "Add attachment"}
          >
            <Plus size={20} strokeWidth={2.4} />
          </button>
          <textarea
            ref={taRef}
            className="composer-input"
            placeholder="Message…"
            value={text}
            rows={1}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={onKeyDown}
            aria-label="Message"
            enterKeyHint="send"
          />
          {generating ? (
            <button type="button" className="send is-stop" onClick={onCancel} aria-label="Stop generating" title="Stop">
              <Square size={14} fill="currentColor" />
            </button>
          ) : (
            <button
              type="button"
              className={`send ${canSend ? "is-ready" : ""}`}
              onClick={submit}
              disabled={!canSend}
              aria-label="Send message"
              title="Send"
            >
              <ArrowUp size={20} strokeWidth={2.6} />
            </button>
          )}
        </div>

        <div className="composer-options" aria-hidden={!expanded}>
          <button type="button" className="opt" tabIndex={expanded ? 0 : -1} onClick={openCamera}>
            <span className="opt-ico">
              <Camera size={18} />
            </span>
            <span>Camera</span>
          </button>
          <button type="button" className="opt" tabIndex={expanded ? 0 : -1} onClick={() => photoRef.current?.click()}>
            <span className="opt-ico">
              <ImageIcon size={18} />
            </span>
            <span>Photo</span>
          </button>
          <button type="button" className="opt" tabIndex={expanded ? 0 : -1} onClick={() => fileRef.current?.click()}>
            <span className="opt-ico">
              <FileText size={18} />
            </span>
            <span>File</span>
          </button>
        </div>
      </div>

      {/* Hidden pickers */}
      <input
        ref={photoRef}
        type="file"
        accept="image/*"
        multiple
        className="sr-only"
        tabIndex={-1}
        onChange={(e) => {
          void addFiles(e.target.files);
          e.target.value = "";
        }}
      />
      <input
        ref={fileRef}
        type="file"
        multiple
        className="sr-only"
        tabIndex={-1}
        onChange={(e) => {
          void addFiles(e.target.files);
          e.target.value = "";
        }}
      />
      <input
        ref={cameraInputRef}
        type="file"
        accept="image/*"
        capture="environment"
        className="sr-only"
        tabIndex={-1}
        onChange={(e) => {
          void addFiles(e.target.files);
          e.target.value = "";
        }}
      />

      {/* Live camera sheet (desktop / https / localhost) */}
      {cameraOpen && (
        <div className="camera-sheet" role="dialog" aria-label="Take a photo">
          <video ref={videoRef} className={`camera-video ${flash ? "is-flash" : ""}`} playsInline muted autoPlay />
          <div className="camera-bar">
            <button type="button" className="camera-cancel" onClick={stopCamera} aria-label="Close camera">
              <X size={18} />
            </button>
            <button type="button" className="camera-snap" onClick={() => void snap()} aria-label="Take photo">
              <span />
            </button>
            <span className="camera-spacer" />
          </div>
        </div>
      )}
      {cameraError && !cameraOpen && (
        <div className="notice" role="status">
          Camera unavailable: {cameraError}
        </div>
      )}
    </div>
  );
}
