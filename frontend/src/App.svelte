<script>
  import { onMount } from 'svelte';

  const SUITS = [
    { key: 'spade', name: '黑桃', symbol: '♠', cls: 'spade' },
    { key: 'heart', name: '红桃', symbol: '♥', cls: 'heart' },
    { key: 'club', name: '梅花', symbol: '♣', cls: 'club' },
    { key: 'diamond', name: '方片', symbol: '♦', cls: 'diamond' },
    { key: 'special', name: '王牌 & 牌盒', symbol: '★', cls: 'special', note: '不参与进度' },
  ];

  const TIER_LABEL = { red: '红', gold: '金', purple: '紫', blue: '蓝', green: '绿' };

  let catalog = $state([]);
  let collected = $state([]);
  let loading = $state(true);
  let loadError = $state('');
  let lastSaved = $state(null);
  let toast = $state('');
  let confirmReset = $state(false);

  // ---- 登录 / 账号 ----
  let user = $state(null);
  let source = $state('local');
  let cloudDiffers = $state(false);
  let cloudCount = $state(0);
  let showAuth = $state(false);
  let authMode = $state('login'); // login | register
  let authUser = $state('');
  let authPass = $state('');
  let authErr = $state('');
  let authBusy = $state(false);
  // 三个互相独立的开关：登录框显示密码 / 修改密码弹窗是否打开 / 修改密码框显示密码
  let showAuthPw = $state(false);
  let pwModalOpen = $state(false);
  let showNewPw = $state(false);
  let pwOld = $state('');
  let pwNew = $state('');
  let pwErr = $state('');
  let pwOk = $state('');
  let cloudEnabled = $state(false);
  let isAdmin = $state(false);
  let showAdmin = $state(false);
  let adminStats = $state(null);
  let adminUsers = $state([]);
  let adminScope = $state('admins'); // admins | users | all
  let usersLoaded = $state(false);
  let protectedAdmin = $state('');
  let adminLoading = $state(false);
  let adminErr = $state('');
  let adminDetail = $state(null); // { userId, username, collected }
  let adminPwTarget = $state(null);
  let adminPwValue = $state('');
  let importText = $state('');
  let showImport = $state(false);
  let importErr = $state('');
  let importMode = $state('replace'); // replace | merge

  let owned = $derived(new Set(collected));
  let cardIdSet = $derived(new Set(catalog.map((c) => c.id)));
  // 进度只统计 54 张牌，牌盒单独作为状态显示，不计入进度。
  let total = $derived(catalog.filter((c) => c.suit !== 'box').length);
  let count = $derived(catalog.filter((c) => c.suit !== 'box' && owned.has(c.id)).length);
  let pct = $derived(total ? Math.round((count / total) * 100) : 0);

  function suitKey(card) {
    return card.suit === 'joker' || card.suit === 'box' ? 'special' : card.suit;
  }

  let groups = $derived(
    SUITS.map((s) => {
      const cards = catalog.filter((c) => suitKey(c) === s.key);
      const counted = s.key === 'special' ? cards.filter((c) => c.suit !== 'box') : cards;
      return {
        ...s,
        cards: cards.map((c) => ({ ...c, owned: owned.has(c.id) })),
        got: counted.filter((c) => owned.has(c.id)).length,
        countTotal: counted.length,
      };
    })
  );

  let boxOwned = $derived(owned.has('box'));
  let missing = $derived(catalog.filter((c) => c.suit !== 'box' && !owned.has(c.id)));
  let cardsComplete = $derived(total > 0 && count === total);
  let missingCount = $derived(missing.length);
  let localIds = $state([]);

  function shortName(c) {
    return c.suit === 'joker' || c.suit === 'box' ? c.rank : `${c.symbol}${c.rank}`;
  }

  // 缺牌清单里的颜色也跟花色走：红桃/方片红，黑桃/梅花白，大王/牌盒红，小王金
  function chipClass(c) {
    if (c.suit === 'heart' || c.suit === 'diamond') return 'red';
    if (c.suit === 'spade' || c.suit === 'club') return 'ink';
    return c.id === 'joker-small' ? 'gold' : 'red';
  }

  let toastTimer;
  function showToast(msg) {
    toast = msg;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ''), 2200);
  }

  let seq = 0;
  let queue = Promise.resolve();

  function toggle(card) {
    collected = owned.has(card.id) ? collected.filter((x) => x !== card.id) : [...collected, card.id];
    const my = ++seq;
    queue = queue.then(async () => {
      try {
        const res = await fetch('/api/toggle', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ id: card.id }),
        });
        if (!res.ok) throw new Error('bad status');
        const data = await res.json();
        if (my === seq) collected = data.collected;
        lastSaved = new Date();
      } catch (e) {
        showToast('保存失败，正在重新同步…');
        await refresh();
      }
    });
  }

  async function refresh() {
    try {
      const res = await fetch('/api/state');
      if (!res.ok) throw new Error('bad status');
      const data = await res.json();
      collected = data.collected;
      source = data.source || 'local';
      user = data.user ?? null;
      isAdmin = !!data.isAdmin;
      cloudDiffers = !!data.cloudDiffers;
      cloudCount = (data.cloudCollected || []).filter((id) => id !== 'box').length;
      lastSaved = new Date();
    } catch (e) {
      loadError = '无法连接后端服务，请确认 Rust 后端已启动（默认 :8080）';
    }
  }

  async function reset() {
    confirmReset = false;
    try {
      const res = await fetch('/api/reset', { method: 'POST' });
      if (!res.ok) throw new Error('bad status');
      const data = await res.json();
      collected = data.collected;
      lastSaved = new Date();
      showToast('进度已清空');
    } catch (e) {
      showToast('重置失败，请稍后再试');
    }
  }

  async function copyMissing() {
    const boxNote = boxOwned ? '' : '（牌盒还没拿到）';
    const text = missing.length
      ? `阿萨拉牌还缺 ${missing.length} 张${boxNote}：` + missing.map((c) => c.name).join('、')
      : `54 张阿萨拉牌已集齐${boxNote}！`;
    try {
      await navigator.clipboard.writeText(text);
      showToast('已复制缺牌清单');
    } catch (e) {
      showToast('复制失败，请手动选择');
    }
  }

  async function api(path, opts = {}) {
    const res = await fetch(path, {
      headers: { 'Content-Type': 'application/json' },
      ...opts,
    });
    let data = {};
    try {
      data = await res.json();
    } catch (e) {
      data = {};
    }
    if (!res.ok) throw new Error(data.error || `请求失败 (${res.status})`);
    return data;
  }

  async function submitAuth() {
    authErr = '';
    authBusy = true;
    try {
      const path = authMode === 'login' ? '/api/auth/login' : '/api/auth/register';
      const data = await api(path, { method: 'POST', body: JSON.stringify({ username: authUser, password: authPass }) });
      user = data.user;
      isAdmin = !!data.isAdmin;
      showAuth = false;
      authPass = '';
      showToast(authMode === 'login' ? `欢迎回来，${data.user}` : `注册成功，已自动登录：${data.user}`);
      await refresh();
    } catch (e) {
      authErr = e.message;
    } finally {
      authBusy = false;
    }
  }

  async function doLogout() {
    try {
      await api('/api/auth/logout', { method: 'POST' });
    } catch (e) {
      /* 忽略 */
    }
    user = null;
    cloudDiffers = false;
    showToast('已退出登录');
    await refresh();
  }

  async function submitPassword() {
    pwErr = '';
    pwOk = '';
    try {
      await api('/api/auth/password', {
        method: 'POST',
        body: JSON.stringify({ oldPassword: pwOld, newPassword: pwNew }),
      });
      pwOk = '密码已修改，其他设备的登录已失效';
      pwOld = '';
      pwNew = '';
    } catch (e) {
      pwErr = e.message;
    }
  }

  async function syncToCloud() {
    try {
      const data = await api('/api/sync/to-cloud', { method: 'POST' });
      collected = data.collected;
      cloudDiffers = false;
      showToast('本地进度已上传到云端');
      await refresh();
    } catch (e) {
      showToast(e.message);
    }
  }

  async function syncFromCloud() {
    try {
      const data = await api('/api/sync/from-cloud', { method: 'POST' });
      collected = data.collected;
      cloudDiffers = false;
      showToast('云端进度已同步到本地');
    } catch (e) {
      showToast(e.message);
    }
  }

  // ---------- JSON 导出 / 导入 ----------
  const EXPORT_FORMAT = 'asala-cardbox/v1';

  function exportJson() {
    const data = {
      format: EXPORT_FORMAT,
      exportedAt: new Date().toISOString(),
      user: user ?? null,
      total: catalog.length,
      cardsTotal: total,
      collected: collected.filter((id) => id !== 'box'),
      boxOwned: owned.has('box'),
      collectedWithBox: collected,
    };
    const blob = new Blob([JSON.stringify(data, null, 2)], {
      type: 'application/json;charset=utf-8',
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    const stamp = new Date().toISOString().slice(0, 19).replace(/[:T]/g, '-');
    a.href = url;
    a.download = `asala-cardbox-${user ?? 'local'}-${stamp}.json`;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    URL.revokeObjectURL(url);
    showToast('已导出 JSON 文件');
  }

  function exportToClipboard() {
    const data = {
      format: EXPORT_FORMAT,
      exportedAt: new Date().toISOString(),
      user: user ?? null,
      collected: collected.filter((id) => id !== 'box'),
      boxOwned: owned.has('box'),
      collectedWithBox: collected,
    };
    navigator.clipboard
      .writeText(JSON.stringify(data, null, 2))
      .then(() => showToast('已复制 JSON 到剪贴板'))
      .catch(() => showToast('复制失败，请改用下载文件'));
  }

  async function applyImport(data, mode) {
    // 兼容多种字段名，尽量宽容
    const raw =
      data.collectedWithBox ??
      data.collected ??
      data.cards ??
      data.ids ??
      (Array.isArray(data) ? data : []);
    const ids = (Array.isArray(raw) ? raw : [])
      .map((x) => (typeof x === 'string' ? x : x && (x.id || x.cardId)))
      .filter((x) => typeof x === 'string' && cardIdSet.has(x));

    if (ids.length === 0 && !data.boxOwned && !data.hasBox) {
      throw new Error('文件里没有识别到任何有效的牌 id');
    }

    const set = new Set(ids);
    if (data.boxOwned || data.hasBox || set.has('box')) set.add('box');

    if (mode === 'merge') {
      for (const id of set) collected = [...collected, id];
      collected = [...new Set(collected)];
    } else {
      collected = [...set];
    }

    const body = JSON.stringify({ ids: collected });
    const res = await fetch('/api/set', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body,
    });
    if (!res.ok) throw new Error('保存失败');
    const st = await res.json();
    collected = st.collected;
    showToast(mode === 'merge' ? `已合并导入 ${set.size} 张` : `已导入 ${set.size} 张`);
  }

  async function doImportText() {
    importErr = '';
    try {
      const data = JSON.parse(importText);
      await applyImport(data, importMode);
      showImport = false;
      importText = '';
    } catch (e) {
      importErr = e.message || 'JSON 解析失败';
    }
  }

  async function onImportFile(e) {
    const file = e.target.files && e.target.files[0];
    if (!file) return;
    importErr = '';
    try {
      const text = await file.text();
      importText = text;
      const data = JSON.parse(text);
      await applyImport(data, importMode);
      showImport = false;
      importText = '';
    } catch (err) {
      importErr = err.message || '读取文件失败';
    } finally {
      e.target.value = '';
    }
  }

  async function loadAdmin(scope = adminScope) {
    adminLoading = true;
    adminErr = '';
    try {
      const st = await api('/api/admin/stats');
      adminStats = st;
      // 只有切到普通用户 / 全部时才去查普通用户，默认只查管理员
      if (scope === 'admins') {
        const us = await api('/api/admin/users?scope=admins');
        adminUsers = us.users || [];
        protectedAdmin = us.protectedAdmin || protectedAdmin;
        usersLoaded = false;
      } else {
        const us = await api(`/api/admin/users?scope=${scope}`);
        adminUsers = us.users || [];
        protectedAdmin = us.protectedAdmin || protectedAdmin;
        usersLoaded = true;
      }
    } catch (e) {
      adminErr = e.message;
    } finally {
      adminLoading = false;
    }
  }

  async function switchAdminScope(scope) {
    adminScope = scope;
    await loadAdmin(scope);
  }

  async function adminViewCards(u) {
    try {
      const d = await api(`/api/admin/users/${u.id}/cards`);
      adminDetail = d;
    } catch (e) {
      showToast(e.message);
    }
  }

  async function adminResetUser(u) {
    if (!confirm(`确定清空「${u.username}」的全部牌数据？`)) return;
    try {
      await api(`/api/admin/users/${u.id}/reset`, { method: 'POST' });
      showToast(`已清空 ${u.username} 的进度`);
      await loadAdmin(adminScope);
      if (adminDetail?.userId === u.id) adminDetail = null;
    } catch (e) {
      showToast(e.message);
    }
  }

  async function adminDeleteUser(u) {
    if (!confirm(`确定删除用户「${u.username}」？该用户的牌数据会一并删除。`)) return;
    try {
      await api(`/api/admin/users/${u.id}/delete`, { method: 'POST' });
      showToast(`已删除 ${u.username}`);
      await loadAdmin(adminScope);
    } catch (e) {
      showToast(e.message);
    }
  }

  async function adminSetAdmin(u, makeAdmin) {
    try {
      await api(`/api/admin/users/${u.id}/admin`, { method: 'POST', body: JSON.stringify({ isAdmin: makeAdmin }) });
      showToast(makeAdmin ? `${u.username} 已设为管理员` : `已取消 ${u.username} 的管理员权限`);
      await loadAdmin(adminScope);
    } catch (e) {
      showToast(e.message);
    }
  }

  async function adminResetPassword(u) {
    const pwd = adminPwValue;
    if (!pwd || pwd.length < 6) {
      showToast('密码至少 6 位');
      return;
    }
    try {
      await api(`/api/admin/users/${u.id}/password`, { method: 'POST', body: JSON.stringify({ password: pwd }) });
      showToast(`已重置 ${u.username} 的密码`);
      adminPwTarget = null;
      adminPwValue = '';
    } catch (e) {
      showToast(e.message);
    }
  }

  onMount(async () => {
    try {
      const [cRes, sRes] = await Promise.all([fetch('/api/cards'), fetch('/api/state')]);
      if (!cRes.ok || !sRes.ok) throw new Error('bad status');
      const cat = await cRes.json();
      const st = await sRes.json();
      catalog = cat.cards;
      collected = st.collected;
      source = st.source || 'local';
      user = st.user ?? null;
      isAdmin = !!st.isAdmin;
      cloudDiffers = !!st.cloudDiffers;
      cloudCount = (st.cloudCollected || []).filter((id) => id !== 'box').length;
    } catch (e) {
      loadError = '无法连接后端服务，请确认 Rust 后端已启动（默认 :8080）';
    } finally {
      loading = false;
    }
  });
</script>

<svelte:head>
  <title>阿萨拉牌盒 · 收集记录</title>
</svelte:head>

<div class="page">
  <header class="hero">
    <div class="hero-main">
      <div class="kicker"><span class="dot"></span> 三角洲行动 · S10 裂变赛季</div>
      <h1>阿萨拉牌盒 <span class="thin">收集记录</span></h1>
      <p class="sub">
        记录 54 张阿萨拉扑克牌的收集进度，点一下牌面即可标记。牌盒单独标记、不计入进度。进度存在浏览器 Cookie 里，不用登录。
      </p>
    </div>
    <div class="hero-side">
      <div class="hero-links">
        <a class="hero-link" href="https://github.com/a645162/asala-cardbox" target="_blank" rel="noopener noreferrer">
          <span class="link-ic">★</span>
          <span class="link-tx">
            <b>GitHub 源码</b>
            <i>a645162/asala-cardbox</i>
          </span>
        </a>
        <a class="hero-link" href="https://asala.konghaomin.cn" target="_blank" rel="noopener noreferrer">
          <span class="link-ic">◆</span>
          <span class="link-tx">
            <b>本站地址</b>
            <i>asala.konghaomin.cn</i>
          </span>
        </a>
      </div>
      <div class="hero-badge" aria-hidden="true">
        <span class="badge-corner tl">A</span>
        <span class="badge-suit">♠</span>
        <span class="badge-corner br">A</span>
      </div>
    </div>
  </header>

  {#if loading}
    <div class="panel center">正在读取牌盒…</div>
  {:else if loadError}
    <div class="panel center error">{loadError}</div>
  {:else}
    <section class="panel progress">
      <div class="progress-head">
        <div class="progress-num">
          <span class="big">{count}</span><span class="of">/ {total}</span>
          <span class="pct">{pct}%</span>
        </div>
        <div class="progress-meta">
          <div class="meta-row">
            <span>还缺 <b>{total - count}</b> 张</span>
            <span class="box-flag" class:on={boxOwned}>
              牌盒 <b>{boxOwned ? '已拥有' : '未拥有'}</b>
            </span>
          </div>
          <div class="bar" role="progressbar" aria-valuenow={count} aria-valuemin="0" aria-valuemax={total}>
            <div class="bar-fill" style="width: {pct}%"></div>
          </div>
          <div class="meta-foot">
            {#if lastSaved}
              <span>进度已写入 Cookie · {lastSaved.toLocaleTimeString('zh-CN', { hour12: false })}</span>
            {:else}
              <span>进度保存在 Cookie（asala_progress）</span>
            {/if}
          </div>
        </div>
      </div>

      <div class="suit-bar">
        {#each groups as g (g.key)}
          <div class="suit-chip {g.cls}">
            <span class="sym">{g.symbol}</span>
            <span class="nm">{g.name}</span>
            <span class="cnt">{g.got}/{g.countTotal}</span>
          </div>
        {/each}
      </div>

      {#if cardsComplete && boxOwned}
        <div class="banner done">
          <span class="banner-icon">✦</span>
          <div>
            <strong>54 张 + 牌盒，整套集齐！</strong>
            <p>不重复的 54 张阿萨拉牌已全部收纳进牌盒，可以把牌盒带进局内，和队友开牌局了。</p>
          </div>
        </div>
      {:else if cardsComplete && !boxOwned}
        <div class="banner warn">
          <span class="banner-icon">!</span>
          <div>
            <strong>54 张牌已全部集齐，只差牌盒</strong>
            <p>牌盒是红色工艺藏品，可在军需处·医疗部门用滑膛枪展品、本地特色首饰、燃料电池兑换（仅未拥有时可兑），或局内保险箱 / 衣服口袋拾取。</p>
          </div>
        </div>
      {/if}
    </section>

    <section class="panel account">
      <div class="account-left">
        {#if user}
          <span class="avatar">{user.slice(0, 1).toUpperCase()}</span>
          <div class="account-tx">
            <b>{user}</b>
            <i class="src-tag {source}">
              {source === 'cloud' ? '云端存储 · PostgreSQL' : '本地存储 · Cookie'}
            </i>
          </div>
        {:else}
          <span class="avatar guest">?</span>
          <div class="account-tx">
            <b>未登录</b>
            <i class="src-tag local">本地存储 · Cookie（换设备会丢）</i>
          </div>
        {/if}
      </div>
      <div class="account-actions">
        {#if user}
          {#if isAdmin}
            <button class="btn primary" onclick={() => { showAdmin = true; adminScope = 'admins'; loadAdmin('admins'); }}>后台管理</button>
          {/if}
          <button class="btn ghost" onclick={() => { pwErr = ''; pwOk = ''; showNewPw = false; pwModalOpen = true; }}>修改密码</button>
          <button class="btn ghost" onclick={doLogout}>退出登录</button>
        {:else}
          <button class="btn primary" onclick={() => { authMode = 'login'; authErr = ''; showAuth = true; }}>登录 / 注册</button>
        {/if}
      </div>
    </section>

    {#if user && cloudDiffers}
      <section class="panel conflict">
        <div class="conflict-tx">
          <strong>本地与云端进度不一致</strong>
          <p>本地 <b>{count}</b> 张，云端 <b>{cloudCount}</b> 张。选一份作为准：</p>
        </div>
        <div class="conflict-actions">
          <button class="btn primary" onclick={syncToCloud}>用本地覆盖云端</button>
          <button class="btn ghost" onclick={syncFromCloud}>用云端覆盖本地</button>
        </div>
      </section>
    {/if}

    <section class="panel missing">
      <div class="missing-head">
        <div class="missing-title">
          <span class="missing-badge">{missingCount}</span>
          <div class="missing-tt">
            <h2>缺牌清单</h2>
            <p class="missing-sub">还差 {missingCount} 张没收集，跑图时专挑这些</p>
          </div>
        </div>
        <div class="missing-actions">
          <button class="btn ghost" onclick={copyMissing}>复制清单</button>
          <button class="btn ghost" onclick={exportJson}>导出 JSON</button>
          <button class="btn ghost" onclick={() => { importErr = ''; importText = ''; showImport = true; }}>导入 JSON</button>
          {#if confirmReset}
            <button class="btn danger" onclick={reset}>确认清空</button>
            <button class="btn ghost" onclick={() => (confirmReset = false)}>取消</button>
          {:else}
            <button class="btn ghost" onclick={() => (confirmReset = true)}>重置进度</button>
          {/if}
        </div>
      </div>
      {#if missing.length === 0}
        <p class="all-done">没有缺牌，牌盒 + 54 张牌已全部点亮。</p>
      {:else}
        <div class="missing-list">
          {#each missing as c (c.id)}
            <span class="miss-chip {chipClass(c)}" title={c.name}>{shortName(c)}</span>
          {/each}
        </div>
      {/if}
      <div class="legend">
        <div class="legend-row">
          <span class="legend-label">花色</span>
          <span><i class="lg ink"></i>黑桃 / 梅花</span>
          <span><i class="lg red"></i>红桃 / 方片</span>
          <span><i class="lg gold"></i>小王</span>
          <span><i class="lg red"></i>大王 / 牌盒</span>
        </div>
        <div class="legend-row">
          <span class="legend-label">牌面小圆点 · 稀有度</span>
          <span><i class="lg red"></i>红</span>
          <span><i class="lg gold"></i>金</span>
          <span><i class="lg purple"></i>紫</span>
          <span><i class="lg blue"></i>蓝</span>
          <span><i class="lg green"></i>绿</span>
        </div>
      </div>
    </section>

    {#each groups as g (g.key)}
      <section class="panel suit-block {g.cls}">
        <div class="suit-head">
          <div class="suit-title">
            <span class="suit-sym">{g.symbol}</span>
            <h2>{g.name}</h2>
          </div>
          <span class="suit-count">
            {#if g.note}<em>{g.note}</em>{/if}
            {g.got} / {g.countTotal}
          </span>
        </div>
        <div class="card-grid">
          {#each g.cards as card (card.id)}
            <button
              class="card suit-{card.suit} tier-{card.tier} {card.owned ? 'owned' : ''}"
              onclick={() => toggle(card)}
              aria-pressed={card.owned}
              aria-label="{card.name}，{card.owned ? '已收集' : '未收集'}"
              title="{card.name}（{TIER_LABEL[card.tier]}）"
            >
              {#if card.suit === 'joker' || card.suit === 'box'}
                <span class="card-sym">{card.symbol}</span>
                <span class="card-rank small">{card.rank}</span>
              {:else}
                <span class="card-corner tl">{card.rank}</span>
                <span class="card-sym">{card.symbol}</span>
                <span class="card-corner br">{card.rank}</span>
              {/if}
              {#if card.owned}
                <span class="check" aria-hidden="true">✓</span>
                <span class="tier-dot tier-{card.tier}" aria-hidden="true"></span>
              {/if}
            </button>
          {/each}
        </div>
      </section>
    {/each}

    <footer class="foot">
      <p>进度（54 张牌）存储：浏览器 Cookie <code>asala_progress</code>（7 字节位图 + 时间戳，有效期 1 年），牌盒单独标记、不计入进度。换设备或清理浏览器数据前，先「复制清单」或截图备份。</p>
      <p>牌面稀有度与兑换方式参考游戏内数据及玩家攻略，版本更新后以游戏内为准。</p>
    </footer>
  {/if}

  {#if showAuth}
    <div class="modal-mask" role="presentation" onclick={() => (showAuth = false)}>
      <div class="modal" role="dialog" aria-modal="true" aria-label="账号" onclick={(e) => e.stopPropagation()}>
        <div class="modal-head">
          <h3>{authMode === 'login' ? '登录' : '注册'}</h3>
          <button class="modal-x" onclick={() => (showAuth = false)} aria-label="关闭">×</button>
        </div>

        <div class="tabs">
          <button class="tab {authMode === 'login' ? 'on' : ''}" onclick={() => { authMode = 'login'; authErr = ''; }}>登录</button>
          <button class="tab {authMode === 'register' ? 'on' : ''}" onclick={() => { authMode = 'register'; authErr = ''; }}>注册</button>
        </div>

        <label class="field">
          <span>用户名</span>
          <input type="text" bind:value={authUser} autocomplete="username" placeholder="2–32 位字符" />
        </label>
        <label class="field">
          <span>密码</span>
          <input type={showAuthPw ? 'text' : 'password'} bind:value={authPass} autocomplete={authMode === 'login' ? 'current-password' : 'new-password'} placeholder="至少 6 位" />
        </label>

        <label class="chk">
          <input type="checkbox" bind:checked={showAuthPw} />
          <span>显示密码</span>
        </label>

        {#if authErr}<p class="form-err">{authErr}</p>{/if}

        <button class="btn primary wide" disabled={authBusy} onclick={submitAuth}>
          {authBusy ? '处理中…' : authMode === 'login' ? '登录' : '注册并登录'}
        </button>
        <p class="form-note">
          登录后进度存到服务器 PostgreSQL，换设备登录同一账号自动同步；不登录则只存在本机 Cookie。
        </p>
      </div>
    </div>
  {/if}

  {#if pwModalOpen}
    <div class="modal-mask" role="presentation" onclick={() => (pwModalOpen = false)}>
      <div class="modal" role="dialog" aria-modal="true" aria-label="修改密码" onclick={(e) => e.stopPropagation()}>
        <div class="modal-head">
          <h3>修改密码</h3>
          <button class="modal-x" onclick={() => (pwModalOpen = false)} aria-label="关闭">×</button>
        </div>
        <label class="field">
          <span>原密码</span>
          <input type={showNewPw ? 'text' : 'password'} bind:value={pwOld} autocomplete="current-password" />
        </label>
        <label class="field">
          <span>新密码</span>
          <input type={showNewPw ? 'text' : 'password'} bind:value={pwNew} autocomplete="new-password" placeholder="至少 6 位" />
        </label>
        <label class="chk">
          <input type="checkbox" bind:checked={showNewPw} />
          <span>显示密码</span>
        </label>
        {#if pwErr}<p class="form-err">{pwErr}</p>{/if}
        {#if pwOk}<p class="form-ok">{pwOk}</p>{/if}
        <button class="btn primary wide" onclick={submitPassword}>确认修改</button>
      </div>
    </div>
  {/if}

  {#if showAdmin}
    <div class="modal-mask admin-mask" role="presentation" onclick={() => (showAdmin = false)}>
      <div class="modal admin-modal" role="dialog" aria-modal="true" aria-label="后台管理" onclick={(e) => e.stopPropagation()}>
        <div class="modal-head">
          <h3>后台管理</h3>
          <button class="modal-x" onclick={() => (showAdmin = false)} aria-label="关闭">×</button>
        </div>

        {#if adminStats}
          <div class="stat-row">
            <div class="stat"><b>{adminStats.users}</b><i>用户</i></div>
            <div class="stat"><b>{adminStats.admins}</b><i>管理员</i></div>
            <div class="stat"><b>{adminStats.sessions}</b><i>在线会话</i></div>
            <div class="stat"><b>{adminStats.cardRows}</b><i>牌记录</i></div>
            <div class="stat hl"><b>{adminStats.completed}</b><i>已集齐</i></div>
          </div>
        {/if}

        {#if adminErr}<p class="form-err">{adminErr}</p>{/if}

        <div class="scope-tabs">
          <button class="scope-tab {adminScope === 'admins' ? 'on' : ''}" onclick={() => switchAdminScope('admins')}>
            管理员
          </button>
          <button class="scope-tab {adminScope === 'users' ? 'on' : ''}" onclick={() => switchAdminScope('users')}>
            普通用户
          </button>
          <button class="scope-tab {adminScope === 'all' ? 'on' : ''}" onclick={() => switchAdminScope('all')}>
            全部
          </button>
        </div>

        <div class="admin-users">
          {#if adminLoading}
            <p class="admin-empty">加载中…</p>
          {:else if adminUsers.length === 0}
            <p class="admin-empty">{adminScope === 'admins' ? '没有管理员' : '没有普通用户'}</p>
          {:else}
            <table class="admin-table">
              <thead>
                <tr>
                  <th>用户</th>
                  <th>牌数</th>
                  <th>注册时间</th>
                  <th class="ta-r">操作</th>
                </tr>
              </thead>
              <tbody>
                {#each adminUsers as u (u.id)}
                  <tr>
                    <td>
                      <span class="u-name">{u.username}</span>
                      {#if u.isAdmin}<span class="u-badge">管理员</span>{/if}
                      {#if u.protected}<span class="u-badge locked" title="环境变量 ADMIN_USERNAME 指定的管理员，受保护">锁定</span>{/if}
                    </td>
                    <td class="num">{u.cardCount}/54</td>
                    <td class="dim-tx">{u.createdAt}</td>
                    <td class="ta-r">
                      <div class="row-acts">
                        <button class="mini" onclick={() => adminViewCards(u)}>查看</button>
                        <button class="mini" onclick={() => { adminPwTarget = u; adminPwValue = ''; }}>改密</button>
                        {#if u.isAdmin}
                          {#if !u.protected}
                            <button class="mini" onclick={() => adminSetAdmin(u, false)}>取消管理</button>
                          {/if}
                        {:else}
                          <button class="mini" onclick={() => adminSetAdmin(u, true)}>设为管理</button>
                        {/if}
                        <button class="mini warn" onclick={() => adminResetUser(u)}>清空</button>
                        {#if !u.protected}
                          <button class="mini danger" onclick={() => adminDeleteUser(u)}>删除</button>
                        {/if}
                      </div>
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          {/if}
        </div>

        {#if adminDetail}
          <div class="admin-detail">
            <div class="admin-detail-head">
              <strong>{adminDetail.username} 的牌数据</strong>
              <button class="modal-x" onclick={() => (adminDetail = null)} aria-label="关闭">×</button>
            </div>
            <div class="detail-chips">
              {#if adminDetail.collected.length === 0}
                <p class="admin-empty">该用户还没有牌数据</p>
              {:else}
                {#each adminDetail.collected as cid (cid)}
                  <span class="mini-chip">{cid}</span>
                {/each}
              {/if}
            </div>
          </div>
        {/if}

        {#if adminPwTarget}
          <div class="admin-detail">
            <div class="admin-detail-head">
              <strong>重置「{adminPwTarget.username}」的密码</strong>
              <button class="modal-x" onclick={() => (adminPwTarget = null)} aria-label="关闭">×</button>
            </div>
            <input class="detail-input" type="text" bind:value={adminPwValue} placeholder="新密码，至少 6 位" />
            <p class="form-note">重置后该用户的所有登录会话都会失效。</p>
            <button class="btn primary wide" onclick={() => adminResetPassword(adminPwTarget)}>确认重置</button>
          </div>
        {/if}
      </div>
    </div>
  {/if}

  {#if showImport}
    <div class="modal-mask" role="presentation" onclick={() => (showImport = false)}>
      <div class="modal" role="dialog" aria-modal="true" aria-label="导入 JSON" onclick={(e) => e.stopPropagation()}>
        <div class="modal-head">
          <h3>导入 JSON</h3>
          <button class="modal-x" onclick={() => (showImport = false)} aria-label="关闭">×</button>
        </div>

        <div class="tabs">
          <button class="tab {importMode === 'replace' ? 'on' : ''}" onclick={() => (importMode = 'replace')}>覆盖导入</button>
          <button class="tab {importMode === 'merge' ? 'on' : ''}" onclick={() => (importMode = 'merge')}>合并导入</button>
        </div>
        <p class="form-note" style="margin: -6px 0 12px">
          {importMode === 'replace'
            ? '覆盖：用文件里的牌完全替换当前进度'
            : '合并：把文件里的牌加入当前进度，已有牌保留'}
        </p>

        <label class="btn primary wide io-btn">
          选择 JSON 文件
          <input type="file" accept="application/json,.json" onchange={onImportFile} hidden />
        </label>

        <label class="field" style="margin-top: 12px">
          <span>或直接粘贴 JSON 内容</span>
          <textarea
            class="io-area"
            rows="7"
            bind:value={importText}
            placeholder={'{\n  "collected": ["spade-A", "heart-10"],\n  "boxOwned": false\n}'}
          ></textarea>
        </label>

        {#if importErr}<p class="form-err">{importErr}</p>{/if}

        <div class="io-row">
          <button class="btn ghost" onclick={() => { showImport = false; importErr = ''; }}>取消</button>
          <button class="btn primary" onclick={doImportText} disabled={!importText.trim()}>导入粘贴内容</button>
        </div>
        <p class="form-note">
          支持本站导出的 <code>asala-cardbox/v1</code> 格式，也兼容只含牌 id 数组的简单文件。
        </p>
      </div>
    </div>
  {/if}

  {#if toast}
    <div class="toast" role="status">{toast}</div>
  {/if}
</div>
