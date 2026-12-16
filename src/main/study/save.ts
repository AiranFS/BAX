import { invoke, isTauri } from "@tauri-apps/api/core";

const files = {
  csv: "BAX-matches.csv", notes: "BAX-notes.txt", match: "BAX-match.png", career: "BAX-career.png",
};
type Kind = keyof typeof files;
export type SaveResult = "saved" | "cancelled" | "download";

/** 文本传 UTF-8 字符串，PNG 传本地画布生成的 data URL。文件名固定，不包含账号、比赛号或手记。 */
export async function saveLocal(kind: Kind, value: string): Promise<SaveResult> {
  const image = kind === "career" || kind === "match";
  const prefix = "data:image/png;base64,";
  if (image && !value.startsWith(prefix)) throw Error("PNG");
  if (isTauri()) {
    const content = image ? value.slice(prefix.length) : value;
    const saved = await invoke<boolean>("save_local_export", { kind, content });
    return saved ? "saved" : "cancelled";
  }

  // 普通网页只能确认下载已交给浏览器处理，无法知道用户最终保存的位置或是否取消。
  const link = document.createElement("a");
  link.download = files[kind];
  const type = kind === "csv" ? "text/csv;charset=utf-8" : "text/plain;charset=utf-8";
  link.href = image ? value : URL.createObjectURL(new Blob([value], { type }));
  try {
    link.click();
    return "download";
  } finally {
    if (!image) window.setTimeout(() => URL.revokeObjectURL(link.href), 30_000);
  }
}
