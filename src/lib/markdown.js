import { ACTION_KINDS, isActionLang, parseActionItems } from './aiActions.js';
import { t } from './i18n.svelte.js';
import { fmtInt } from './format.js';
// Trình hiển thị markdown nhỏ gọn và AN TOÀN cho câu trả lời của AI (không thêm thư viện).
// Luôn escape HTML trước, sau đó mới thêm các thẻ do chính file này tạo ra -> model không thể chèn HTML/JS.
// Hỗ trợ (kiểu GitHub): đoạn văn, tiêu đề #..######, **đậm**, *nghiêng*, ***cả hai***, ~~gạch~~, `code`,
// khối ``` / ~~~, danh sách - * + / 1. (lồng nhau, checklist [ ] [x]), trích dẫn > (lồng nhau), bảng | a | b |
// (căn lề :---:), đường kẻ ---, ký tự thoát \*.
// Liên kết [chữ](url) hiển thị dạng chữ (url ở tooltip), không tạo <a> để webview không bị điều hướng đi.

const ESC = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };
const UNESC = Object.fromEntries(Object.entries(ESC).map(([c, e]) => [e, c]));
export function escapeHtml(s) {
  return String(s).replace(/[&<>"']/g, (c) => ESC[c]);
}
const unescapeHtml = (s) => s.replace(/&(?:amp|lt|gt|quot|#39);/g, (e) => UNESC[e]);

// ---------------- trong dòng ----------------

const PH = '\u0000'; // đánh dấu chỗ giữ (code, link, ký tự thoát) để không bị định dạng lại

// Đoạn chữ có đường dẫn Windows viết thường (C:\Users\An\.gradle, %TEMP%\_x, \\máy\chung\.cache, HKLM\_x) mà model không
// thoát dấu \: dấu \ trước `. _ - ( #`… là của đường dẫn, không phải ký tự thoát của markdown.
const RE_PATH = /[A-Za-z0-9%:]\\[A-Za-z0-9]|(?:^|[^A-Za-z])[A-Za-z]:\\(?!\\)|%[^%\s]+%\\(?!\\)|(?:^|[^\\])\\\\[\w.$-]+\\(?!\\)|\bHK(?:LM|CU|CR|U|CC|EY_[A-Z_]+)\\(?!\\)/;
const RE_ESCAPE = /\\([\\`*_{}\[\]()#+\-.!|~])/g;

/** Bỏ dấu \ của ký tự thoát, giữ ký tự sau nó khỏi bị định dạng (\* \_ \| …). */
function unescapeMd(s, hold) {
  if (!RE_PATH.test(s)) return s.replace(RE_ESCAPE, (_, c) => hold(c));
  return s.replace(RE_ESCAPE, (m, c, at) => {
    if (c === '|' || c === '`') return hold(c);
    if (c !== '*') return hold(m);
    if (!/[\p{L}\p{N}%:)\]_*.]/u.test(s[at - 1] || '')) return hold(c); // \* đứng riêng (không nối vào đường dẫn)
    // C:\Game\** = hết chữ đậm sau một đường dẫn; C:\Temp\*.log = ký tự đại diện
    return s[at + 2] === '*' ? hold('\\') + c : hold(m);
  });
}

/** Định dạng trong dòng; đầu vào ĐÃ được escape. */
function inline(s) {
  const keep = [];
  const hold = (html) => PH + (keep.push(html) - 1) + PH;
  const RE_PH = /\u0000(\d+)\u0000/g;

  // code span: `a`, ``a ` b``
  s = s.replace(/(`+)([\s\S]*?[^`])\1(?!`)/g, (_, _t, c) => {
    const body = c.length > 2 && c.startsWith(' ') && c.endsWith(' ') ? c.slice(1, -1) : c;
    return hold('<code>' + body + '</code>');
  });
  s = unescapeMd(s, hold);
  // liên kết [chữ](url) -> chữ, url ở tooltip
  s = s.replace(/\[([^\]\n]+)\]\(\s*([^)\s]+)(?:\s+&quot;[^\n]*?&quot;)?\s*\)/g, (_, label, url) =>
    hold(`<span class="md-link" title="${url.replace(RE_PH, (_p, n) => keep[+n].replace(/<[^>]*>/g, ''))}">` + emphasis(label) + '</span>'),
  );
  s = emphasis(s);
  // chỗ giữ có thể nằm trong chỗ giữ khác (nhãn liên kết có `code`)
  for (let k = 0; k < 4 && s.includes(PH); k++) s = s.replace(RE_PH, (_, n) => keep[+n]);
  return s;
}

function emphasis(s) {
  return s
    .replace(/\*\*\*(?=\S)([\s\S]*?\S)\*\*\*/g, '<strong><em>$1</em></strong>')
    .replace(/\*\*(?=\S)([\s\S]*?\S)\*\*/g, '<strong>$1</strong>')
    .replace(/(^|[^\w])__(?=\S)([\s\S]*?\S)__(?!\w)/g, '$1<strong>$2</strong>')
    .replace(/(^|[^*\w])\*([^\s*](?:[^*\n]*?[^\s*])?)\*(?![*\w])/g, '$1<em>$2</em>')
    .replace(/(^|[^\w])_([^\s_](?:[^_\n]*?[^\s_])?)_(?!\w)/g, '$1<em>$2</em>')
    .replace(/~~(?=\S)([\s\S]*?\S)~~/g, '<del>$1</del>');
}

// ---------------- khối ----------------

// thụt lề bao nhiêu cũng là khối mã: trình này không có khối mã kiểu thụt 4 dấu cách, và model hay thụt khối trong danh sách
const RE_FENCE = /^\s*(`{3,}|~{3,})\s*([\w+#.-]*)/;
/** Dòng đóng của khối mở bằng `mark` (thụt lề tuỳ ý với khối đề xuất và khi tìm dòng đóng trong danh sách). */
const closeOf = (mark, any) => new RegExp((any ? '^\\s*' : '^ {0,3}') + (mark[0] === '`' ? '`' : '~') + '{' + mark.length + ',}\\s*$');
const RE_HR = /^ {0,3}([-*_])(?:\s*\1){2,}\s*$/;
const RE_HEAD = /^ {0,3}(#{1,6})\s+(.*?)(?:\s+#+)?\s*$/;
const RE_QUOTE = /^ {0,3}&gt;\s?/;
const RE_ITEM = /^(\s*)([-*+]|\d{1,9}[.)])(\s+|$)(.*)$/;

const indentOf = (l) => l.match(/^\s*/)[0].replace(/\t/g, '    ').length;

/** Bỏ tối đa n khoảng trắng đầu dòng (tab tính 4). */
function dedent(l, n) {
  let i = 0, w = 0;
  while (i < l.length && w < n && (l[i] === ' ' || l[i] === '\t')) { w += l[i] === '\t' ? 4 : 1; i++; }
  return l.slice(i);
}

/** Tách một dòng bảng thành các ô (bỏ | ở hai đầu, không cắt | nằm trong `code` hoặc \|). */
function cells(line) {
  let t = line.trim();
  if (t.startsWith('|')) t = t.slice(1);
  if (t.endsWith('|') && !t.endsWith('\\|')) t = t.slice(0, -1);
  const out = [];
  let cur = '', tick = false;
  for (let i = 0; i < t.length; i++) {
    const c = t[i];
    if (c === '\\' && t[i + 1] === '|') { cur += '\\|'; i++; continue; }
    if (c === '`') tick = !tick;
    if (c === '|' && !tick) { out.push(cur.trim()); cur = ''; continue; }
    cur += c;
  }
  out.push(cur.trim());
  return out;
}
const isSep = (l) => l != null && l.includes('-') && /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/.test(l);
const isTableStart = (lines, i) => lines[i].includes('|') && isSep(lines[i + 1]) && cells(lines[i]).length === cells(lines[i + 1]).length;

/** Dòng này có mở đầu một khối khác không (dùng để kết thúc đoạn văn). */
function startsBlock(lines, i) {
  const l = lines[i];
  return RE_FENCE.test(l) || RE_HR.test(l) || RE_HEAD.test(l) || RE_QUOTE.test(l) || RE_ITEM.test(l) || isTableStart(lines, i);
}

function renderTable(lines, i, out) {
  const head = cells(lines[i]);
  const align = cells(lines[i + 1]).map((c) => (c.startsWith(':') && c.endsWith(':') ? 'center' : c.endsWith(':') ? 'right' : c.startsWith(':') ? 'left' : ''));
  const td = (tag, c, k) => `<${tag}${align[k] ? ` style="text-align:${align[k]}"` : ''}>` + inline(c) + `</${tag}>`;
  let html = '<div class="md-table"><table><thead><tr>' + head.map((c, k) => td('th', c, k)).join('') + '</tr></thead><tbody>';
  i += 2;
  while (i < lines.length && lines[i].trim() && lines[i].includes('|')) {
    const row = cells(lines[i]);
    html += '<tr>' + head.map((_, k) => td('td', row[k] ?? '', k)).join('') + '</tr>';
    i++;
  }
  out.push(html + '</tbody></table></div>');
  return i;
}

function renderList(lines, i, out) {
  const first = lines[i].match(RE_ITEM);
  const base = indentOf(first[1]);
  const ordered = /\d/.test(first[2]);
  const start = ordered ? parseInt(first[2], 10) : 1;
  const items = [];
  let loose = false;

  while (i < lines.length) {
    const m = lines[i].match(RE_ITEM);
    if (!m || indentOf(m[1]) > base + 1 || /\d/.test(m[2]) !== ordered) break;
    if (indentOf(m[1]) < base) break;
    // vị trí nội dung = thụt + ký hiệu + khoảng trắng; dòng con thụt từ đây trở vào
    const offset = indentOf(m[1]) + m[2].length + Math.max(1, Math.min(m[3].length, 4));
    const body = [m[4]];
    i++;
    let blank = false;
    let fence = null; // khối mã đang mở trong mục: mọi dòng tới dòng đóng đều thuộc mục, kể cả dòng model quên thụt lề
    const open = (l) => {
      const f = l.match(RE_FENCE);
      const close = f && closeOf(f[1], true);
      fence = close && (!done || lines.slice(i).some((x) => close.test(x))) ? close : null;
    };
    open(m[4]);
    while (i < lines.length) {
      const l = lines[i];
      if (fence) {
        if (fence.test(l)) fence = null;
        body.push(dedent(l, offset));
        i++;
        continue;
      }
      if (!l.trim()) { blank = true; body.push(''); i++; continue; }
      const ind = indentOf(l);
      if (ind >= Math.min(offset, base + 2)) { // thuộc mục hiện tại (kể cả danh sách con)
        if (blank) loose = true;
        blank = false;
        body.push(dedent(l, offset));
        i++;
        open(l);
        continue;
      }
      if (blank) break; // dòng không thụt sau dòng trống -> hết mục
      if (RE_ITEM.test(l) || startsBlock(lines, i)) break;
      body.push(l.trim()); // dòng nối tiếp lười
      i++;
    }
    while (body.length && !body[body.length - 1].trim()) body.pop();
    if (!body.length) body.push(''); // mục rỗng (vd. "- " khi đang stream)
    // dòng trống giữa các mục -> danh sách "thưa"
    const next = blank && i < lines.length && lines[i].match(RE_ITEM);
    if (next && indentOf(next[1]) <= base + 1 && indentOf(next[1]) >= base && /\d/.test(next[2]) === ordered) loose = true;
    items.push(body);
  }

  const lis = items.map((body) => {
    let check = '';
    const t = body[0].match(/^\[([ xX])\]\s+(.*)$/);
    if (t) {
      check = `<span class="md-check${t[1] === ' ' ? '' : ' on'}" aria-hidden="true"></span>`;
      body = [t[2], ...body.slice(1)];
    }
    return `<li${check ? ' class="task"' : ''}>` + check + blocks(body, !loose) + '</li>';
  });
  out.push(ordered ? `<ol${start !== 1 ? ` start="${start}"` : ''}>` + lis.join('') + '</ol>' : '<ul>' + lis.join('') + '</ul>');
  return i;
}

/** Danh sách và trích dẫn lồng nhau tối đa bấy nhiêu tầng, sâu hơn thì hiện nguyên văn (model bị lặp có thể viết hàng nghìn dấu >). */
const MAX_DEPTH = 40;
let depth = 0;

/** Danh sách dòng (đã escape) -> HTML. tight = trong mục danh sách sát nhau, đoạn văn không bọc <p>. */
function blocks(lines, tight = false) {
  if (depth >= MAX_DEPTH) return lines.join('<br>');
  depth++;
  const html = blocksIn(lines, tight);
  depth--;
  return html;
}

function blocksIn(lines, tight) {
  const out = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) { i++; continue; }

    const fence = line.match(RE_FENCE);
    if (fence) {
      const close = closeOf(fence[1], isActionLang(fence[2]));
      const ind = indentOf(line);
      const buf = [];
      i++;
      while (i < lines.length && !close.test(dedent(lines[i], ind))) buf.push(dedent(lines[i++], ind));
      const closed = i < lines.length;
      i++; // bỏ dòng đóng (khối chưa đóng khi đang stream vẫn hiển thị)
      if (isActionLang(fence[2])) {
        out.push(actionCard(fence[2].toLowerCase(), buf, closed));
        continue;
      }
      out.push('<pre class="md-code"' + (fence[2] ? ` data-lang="${fence[2]}"` : '') + '><code>' + buf.join('\n') + '</code></pre>');
      continue;
    }
    if (RE_HR.test(line)) { // --- *** ___ (ưu tiên hơn danh sách như CommonMark)
      out.push('<hr>');
      i++;
      continue;
    }
    const h = line.match(RE_HEAD);
    if (h) {
      const lv = Math.min(6, h[1].length + 2); // # -> h3 (cỡ chữ vừa với khung chat)
      out.push(`<h${lv}>` + inline(h[2]) + `</h${lv}>`);
      i++;
      continue;
    }
    if (isTableStart(lines, i)) { i = renderTable(lines, i, out); continue; }
    if (RE_QUOTE.test(line)) {
      const inner = [];
      while (i < lines.length && lines[i].trim() && (RE_QUOTE.test(lines[i]) || !startsBlock(lines, i))) {
        inner.push(lines[i].replace(RE_QUOTE, ''));
        i++;
      }
      out.push('<blockquote>' + blocks(inner) + '</blockquote>');
      continue;
    }
    if (RE_ITEM.test(line)) {
      i = renderList(lines, i, out);
      continue;
    }
    // đoạn văn: gom tới dòng trống hoặc khối khác
    const para = [line.trim()];
    i++;
    while (i < lines.length && lines[i].trim() && !startsBlock(lines, i)) para.push(lines[i++].trim());
    const html = inline(para.join('\n')).replace(/\n/g, '<br>');
    out.push(tight ? html : '<p>' + html + '</p>');
  }
  return out.join('');
}

// ---------------- đề xuất hành động của trợ lý (khối ```xoa, ```dong_cong… – xem aiActions.js) ----------------
// Thẻ chỉ có nút "Xem lại…" (data-act = loại, data-idx = thứ tự khối hành động trong tin nhắn);
// việc thực hiện luôn qua popup chọn từng mục của ứng dụng, model không tự thao tác được.
// Mỗi khối chỉ được đọc MỘT lần, ở actionCard: thẻ và popup (parseActionBlocks) dùng cùng danh sách mục.
let acts = []; // [{ kind, items }] của lần dựng đang chạy, theo data-idx
let done = true; // tin nhắn đã xong (khối chưa đóng = câu trả lời bị cắt), không phải đang stream

/** buf: các dòng ĐÃ escape HTML. Đọc mục từ chữ gốc rồi escape lại nhãn và lý do. */
function actionCard(kind, buf, closed) {
  const k = ACTION_KINDS[kind];
  const items = parseActionItems(kind, buf.map(unescapeHtml));
  const idx = acts.push({ kind, items }) - 1;
  const over = closed || done;
  const note = (text) => `<div class="muted small">${text}</div>`;
  let list = '', foot = '';
  if (items.length) {
    const shown = items.slice(0, 4).map((x) => `<li><code>${escapeHtml(x.label)}</code>${x.reason ? ` <span class="muted">– ${escapeHtml(x.reason)}</span>` : ''}</li>`).join('');
    const more = items.length > 4 ? `<li class="muted">${t('ai.card.more', { count: items.length - 4, n: fmtInt(items.length - 4) })}</li>` : '';
    list = `<ul>${shown}${more}</ul>`;
  } else if (over && buf.some((l) => l.trim())) list = '<pre class="md-code"><code>' + buf.join('\n') + '</code></pre>';
  if (!over) foot = items.length ? note(t('ai.card.drafting')) : '';
  else if (!closed) foot = note(t('ai.card.cut'));
  else if (items.length) foot = `<button type="button" class="btn sm danger" data-act="${kind}" data-idx="${idx}">${k.button}</button>`;
  const head = items.length ? k.title(items.length) : t(over ? 'ai.card.unread' : 'ai.card.drafting');
  return `<div class="md-del"><div class="md-del-head">${head}</div>${list}${foot}</div>`;
}

function render(src, finished) {
  acts = [];
  done = finished;
  depth = 0;
  const lines = escapeHtml(src || '').replaceAll(PH, '').replace(/\r\n?/g, '\n').split('\n');
  try {
    return blocks(lines);
  } catch (e) {
    // không để một câu trả lời lạ làm hỏng cả khung chat (câu đã lưu thì lần mở nào cũng hỏng)
    console.error('markdown', e);
    acts = [];
    return `<p>${lines.join('<br>')}</p>`;
  }
}

/** Các khối hành động trong câu trả lời (chuỗi thô) -> [{ kind, items }], đúng thứ tự data-idx của renderMarkdown. */
export function parseActionBlocks(src, opts) {
  render(src, opts?.done ?? true);
  return acts;
}

/** markdown (chuỗi thô từ model) -> HTML an toàn. done = false: đang stream, khối cuối có thể chưa đóng. */
export function renderMarkdown(src, opts) {
  return render(src, opts?.done ?? true);
}
