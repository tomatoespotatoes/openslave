import { Fragment, type ReactNode } from "react";

/** Tiny inline markdown: **bold**, *italic*, `code`, [text](url). */
function inline(text: string, keyPrefix: string): ReactNode[] {
  const out: ReactNode[] = [];
  const re = /(\*\*[^*]+\*\*|`[^`]+`|\*[^*\n]+\*|\[[^\]]+\]\((https?:\/\/[^)\s]+)\))/g;
  let last = 0;
  let m: RegExpExecArray | null;
  let i = 0;
  while ((m = re.exec(text))) {
    if (m.index > last) out.push(text.slice(last, m.index));
    const tok = m[0];
    const key = `${keyPrefix}-${i++}`;
    if (tok.startsWith("**")) {
      out.push(<strong key={key}>{tok.slice(2, -2)}</strong>);
    } else if (tok.startsWith("`")) {
      out.push(<code key={key}>{tok.slice(1, -1)}</code>);
    } else if (tok.startsWith("[")) {
      const mm = /^\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)$/.exec(tok);
      out.push(
        <a key={key} href={mm?.[2]} target="_blank" rel="noreferrer noopener">
          {mm?.[1] ?? tok}
        </a>,
      );
    } else {
      out.push(<em key={key}>{tok.slice(1, -1)}</em>);
    }
    last = m.index + tok.length;
  }
  if (last < text.length) out.push(text.slice(last));
  return out;
}

/** Lightweight markdown: fenced code, paragraphs, headings, lists. */
export function MessageContent({ text }: { text: string }) {
  const parts = text.split(/```/);
  return (
    <div className="md">
      {parts.map((part, idx) => {
        if (idx % 2 === 1) {
          // code block; first line may be a language tag
          const nl = part.indexOf("\n");
          const lang = nl > 0 && /^[\w+-]+$/.test(part.slice(0, nl).trim()) ? part.slice(0, nl).trim() : "";
          const code = lang ? part.slice(nl + 1) : part;
          return (
            <pre className="md-code" key={idx} data-lang={lang || undefined}>
              <code>{code.replace(/\n$/, "")}</code>
            </pre>
          );
        }
        const lines = part.split("\n");
        const blocks: ReactNode[] = [];
        let list: string[] = [];
        let listOrdered = false;
        const flushList = () => {
          if (!list.length) return;
          const items = list.map((li, i) => <li key={i}>{inline(li, `l${idx}-${i}`)}</li>);
          blocks.push(listOrdered ? <ol key={`ol-${blocks.length}`}>{items}</ol> : <ul key={`ul-${blocks.length}`}>{items}</ul>);
          list = [];
        };
        for (let i = 0; i < lines.length; i++) {
          const line = lines[i];
          const ul = /^\s*[-*•]\s+(.*)$/.exec(line);
          const ol = /^\s*\d+[.)]\s+(.*)$/.exec(line);
          const h = /^(#{1,4})\s+(.*)$/.exec(line);
          if (ul || ol) {
            if (list.length && listOrdered !== !!ol) flushList();
            listOrdered = !!ol;
            list.push((ul ? ul[1] : ol![1]).trim());
            continue;
          }
          flushList();
          if (!line.trim()) continue;
          if (h) {
            blocks.push(
              <div className="md-h" key={`h${i}`} data-level={h[1].length}>
                {inline(h[2], `h${idx}-${i}`)}
              </div>,
            );
          } else {
            blocks.push(<p key={`p${i}`}>{inline(line, `p${idx}-${i}`)}</p>);
          }
        }
        flushList();
        return <Fragment key={idx}>{blocks}</Fragment>;
      })}
    </div>
  );
}
