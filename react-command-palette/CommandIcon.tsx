import { useEffect, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { invoke, isTauri } from "./bridge";
const icons = new Map<string, Promise<string | null>>();
export function CommandIcon({ id, iconPath, fallback, category }: { id: string; iconPath?: string | null; fallback?: string; category?: string }) {
  const [src, setSrc] = useState<string | null>(iconPath ?? null);
  useEffect(() => {
    let live = true;
    setSrc(iconPath ?? null);
    if (isTauri && id.startsWith("app:") && !iconPath) {
      if (!icons.has(id)) icons.set(id, invoke<string | null>("get_application_icon", { id }).catch(() => null));
      void icons.get(id)!.then(path => { if (live) setSrc(path); });
    }
    return () => { live = false; };
  }, [id, iconPath]);
  if (src) return <img className="command-icon" src={isTauri ? convertFileSrc(src) : src} alt="" onError={() => setSrc(null)} />;
  if (id.startsWith("ext:") && fallback) return <span className="command-icon" aria-hidden>{fallback}</span>;
  return <svg className="command-icon generic-icon" aria-hidden viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
    {id.startsWith("app:") ? <><rect x="3" y="3" width="7" height="7" rx="2"/><rect x="14" y="3" width="7" height="7" rx="2"/><rect x="3" y="14" width="7" height="7" rx="2"/><rect x="14" y="14" width="7" height="7" rx="2"/></> : category === "File" || category === "Folder" ? <><path d="M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9z"/><path d="M14 3v6h6M8 14h8M8 17h5"/></> : <><path d="m8 5-6 7 6 7M16 5l6 7-6 7M14 3l-4 18"/></>}
  </svg>;
}
