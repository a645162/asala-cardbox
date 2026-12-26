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

  let owned = $derived(new Set(collected));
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

  onMount(async () => {
    try {
      const [cRes, sRes] = await Promise.all([fetch('/api/cards'), fetch('/api/state')]);
      if (!cRes.ok || !sRes.ok) throw new Error('bad status');
      const cat = await cRes.json();
      const st = await sRes.json();
      catalog = cat.cards;
      collected = st.collected;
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
    <div class="hero-badge" aria-hidden="true">
      <span class="badge-corner tl">A</span>
      <span class="badge-suit">♠</span>
      <span class="badge-corner br">A</span>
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

    <section class="panel missing">
      <div class="missing-head">
        <h2>缺牌清单</h2>
        <div class="missing-actions">
          <button class="btn ghost" onclick={copyMissing}>复制清单</button>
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
            <span class="miss-chip {chipClass(c)}">{shortName(c)}</span>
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

  {#if toast}
    <div class="toast" role="status">{toast}</div>
  {/if}
</div>
