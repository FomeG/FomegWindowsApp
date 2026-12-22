<script>
  // Trang Ổ cứng, thẻ "Tệp lớn nhất": những tệp chiếm nhiều chỗ nhất trên đĩa trong lần quét đang có (backend chọn sẵn, `du_biggest`).
  // Mọi thao tác (mở, menu, xoá) là của DiskPage, dùng chung với cây thư mục.
  import { du } from './du.svelte.js';
  import { loadPref, savePref } from './prefs.svelte.js';
  import { collator, fmtBytes } from './format.js';
  import { t } from './i18n.svelte.js';
  import DataTable from './DataTable.svelte';
  import FsIcon from './FsIcon.svelte';

  let { onopen, onmenu, ondelete, fmtDate } = $props();

  const COLS = $derived([
    { key: 'name', label: t('disk.col.name'), width: 320, min: 160 },
    { key: 'alloc', label: t('disk.col.alloc'), width: 160, min: 90, align: 'right' },
    { key: 'size', label: t('disk.col.size'), width: 100, min: 70, align: 'right' },
    { key: 'mtime', label: t('disk.col.mtime'), width: 160, min: 90 },
    { key: 'folder', label: t('disk.col.folder'), width: 300, min: 120 },
  ]);
  let sort = $state(loadPref('du:bigSort', { key: 'alloc', desc: true }));
  function setSort(key) {
    sort = sort.key === key ? { key, desc: !sort.desc } : { key, desc: key !== 'name' && key !== 'folder' };
    savePref('du:bigSort', sort);
  }

  const all = $derived((du.big?.files || []).map((f) => ({ ...f, id: f.path, folder: f.path.slice(0, -f.name.length).replace(/(?<!:)\\$/, '') })));
  const max = $derived(all.reduce((m, f) => Math.max(m, f.alloc), 1));
  const rows = $derived.by(() => {
    const { key, desc } = sort;
    const dir = desc ? -1 : 1;
    const text = key === 'name' || key === 'folder';
    return all.slice().sort((a, b) => (text ? collator.compare(a[key], b[key]) : a[key] - b[key]) * dir || b.alloc - a.alloc);
  });

  /** Dạng mà các thao tác của DiskPage nhận. Hộp hỏi xoá ghi chỗ sẽ được trả lại, không phải kích thước khai báo của tệp thưa. */
  const target = (f) => ({ path: f.path, isDir: false, locked: !!f.locked, r: { type: 'file', dir: f.dir, f: { ...f, size: f.alloc } } });
  const TIPS = { 'pagefile.sys': 'disk.big.tip_pagefile', 'hiberfil.sys': 'disk.big.tip_hiberfil', 'swapfile.sys': 'disk.big.tip_swapfile' };
  const lockedTip = (f) => t(TIPS[f.name.toLowerCase()] || 'disk.big.tip_locked');

  let focused = null;
  function onKey(e) {
    if (e.key !== 'Delete' || e.target.closest?.('button')) return;
    const f = rows.find((x) => x.id === focused);
    if (f) { e.preventDefault(); ondelete(target(f), e.shiftKey); }
  }
</script>

{#snippet cell(f, key)}
  {#if key === 'name'}
    <span class="cell-name ellipsis" title={f.path}>
      <FsIcon kind="file" size={13} />
      <span class="ellipsis">{f.name}</span>
      {#if f.locked}<span class="tag nowrap" title={lockedTip(f)}>{t('disk.big.locked')}</span>{/if}
    </span>
  {:else if key === 'alloc'}
    <span class="size-cell">
      <span class="res-bar thin"><span style="width:{(f.alloc / max) * 100}%"></span></span>
      <span class="mono">{fmtBytes(f.alloc)}</span>
    </span>
  {:else if key === 'size'}
    <span class="mono muted">{fmtBytes(f.size)}</span>
  {:else if key === 'mtime'}
    <span class="muted ellipsis nowrap">{fmtDate(f.mtime)}</span>
  {:else}
    <span class="muted ellipsis" title={f.folder}>{f.folder}</span>
  {/if}
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="du-big" onkeydown={onKey}>
  <DataTable
    columns={COLS}
    {rows}
    {sort}
    onsort={setSort}
    storageKey="du-big"
    {cell}
    label={t('disk.view.big')}
    loading={!du.big || (du.scanning && !rows.length)}
    emptyText={du.big?.over ? t('disk.big.over', { size: fmtBytes(du.big.over) }) : t('disk.big.empty')}
    onfocus={(id) => (focused = id)}
    onopen={(f) => onopen(target(f))}
    onmenu={(e, f) => onmenu(target(f), e.clientX, e.clientY, e.shiftKey)}
  />
</div>
