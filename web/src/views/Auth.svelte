<script>
  import { api } from '../lib/api.js';

  let { verticals = [], onauthed } = $props();

  // /app/#/join → add a profile (no account needed), /app/#/claim?handle=… → claim one,
  // /app/#/login and /app/#/register → sign in or create an account.
  function parseHash() {
    const raw = location.hash.startsWith('#') ? location.hash.slice(1) : '';
    const [path, qs] = raw.split('?');
    return { path: path || '', params: new URLSearchParams(qs ?? '') };
  }
  const h = parseHash();
  const startMode =
    h.path === '/join' ? 'contribute' : h.path === '/claim' ? 'claim' : 'login';

  let mode = $state(startMode);
  let form = $state({
    handle: h.path === '/claim' ? (h.params.get('handle') ?? '') : '',
    password: '',
    display_name: '',
    vertical: h.path === '/claim' ? '' : h.path === '/join' ? '' : 'dev',
    bio: '',
    url: h.params.get('url') ?? '',
    bsky_handle: ''
  });
  let err = $state('');
  let busy = $state(false);
  let added = $state(null);
  let claimToken = $state('');
  let claimLooked = $state(false);
  let claimNote = $state('');

  let ordered = $derived([...verticals.filter((v) => !v.nsfw), ...verticals.filter((v) => v.nsfw)]);

  function switchMode(next) {
    err = '';
    added = null;
    mode = next;
    if (next === 'contribute') form.vertical = '';
    if (next === 'register' && !form.vertical) form.vertical = 'dev';
    if (next === 'claim') lookupToken();
  }

  let tokenSeq = 0;
  async function lookupToken() {
    claimLooked = false;
    claimToken = '';
    const hnd = form.handle.trim().replace(/^@/, '').toLowerCase();
    if (!hnd) return;
    const seq = ++tokenSeq;
    try {
      const res = await api.get('/api/claim-token?handle=' + encodeURIComponent(hnd));
      if (seq === tokenSeq) claimToken = res.verify_token;
    } catch {
      if (seq === tokenSeq) claimToken = '';
    } finally {
      if (seq === tokenSeq) claimLooked = true;
    }
  }
  if (mode === 'claim' && form.handle) lookupToken();

  async function submit(e) {
    e.preventDefault();
    err = '';
    claimNote = '';
    busy = true;
    try {
      if (mode === 'contribute') {
        // No account: the URL is the identity. A password is optional and claims this profile.
        added = await api.post('/api/contribute/profile', {
          url: form.url.trim(),
          display_name: form.display_name.trim(),
          vertical: form.vertical,
          bio: form.bio,
          password: form.password ? form.password : null
        });
        if (added.signed_in) {
          onauthed();
          return;
        }
        return;
      }
      if (mode === 'claim') {
        const hnd = form.handle.trim().toLowerCase();
        await api.post('/api/claim', {
          handle: hnd,
          bsky_handle: form.bsky_handle.trim(),
          password: form.password
        });
        await api.post('/api/auth/login', { handle: hnd, password: form.password });
        onauthed();
        return;
      }
      const body =
        mode === 'login'
          ? { handle: form.handle.trim().toLowerCase(), password: form.password }
          : {
              handle: form.handle.trim().toLowerCase(),
              password: form.password,
              display_name: form.display_name || form.handle,
              vertical: form.vertical,
              bio: form.bio
            };
      const res = await api.post(mode === 'login' ? '/api/auth/login' : '/api/auth/register', body);
      onauthed(res.user);
    } catch (e) {
      err = e.message;
    } finally {
      busy = false;
    }
  }
</script>

<div class="auth">
  <div class="card">
    {#if added}
      <h1>{added.already_existing ? 'Already here' : 'Profile added'}</h1>
      <p class="sm muted">
        {#if added.already_existing}
          That link already has a profile. We found it instead of making a second one.
        {:else}
          It is live now. Add more links from your dashboard once you manage it.
        {/if}
      </p>
      <p class="msg msg-ok">
        <a href="/@{added.handle}" target="_blank" rel="noopener">@{added.handle}</a>
        — {added.display_name}
      </p>
      <button class="btn" style="width:100%;margin-top:10px" onclick={() => { const hnd = added.handle; added = null; switchMode('claim'); form.handle = hnd; lookupToken(); }}>
        Claim it with a password or Bluesky
      </button>
      <button class="btn btn-ghost" style="width:100%;margin-top:6px" onclick={() => { added = null; switchMode('login'); }}>
        Sign in
      </button>
    {:else}
    <h1>{mode === 'login' ? 'Sign in' : mode === 'register' ? 'Join Orbital' : mode === 'claim' ? 'Claim a profile' : 'Add a profile'}</h1>
    <p class="sm muted">
      {mode === 'login'
        ? 'Your dashboard: links, traffic, and where you rank.'
        : mode === 'register'
          ? 'Pick the vertical you belong to — that is the leaderboard you start on.'
          : mode === 'claim'
            ? 'Prove the profile is yours by putting a code in your Bluesky bio, then set a password.'
            : 'Paste a link-in-bio page. No account needed — the vertical is read from the link.'}
    </p>

    <div class="switch">
      <button class:on={mode === 'login'} onclick={() => switchMode('login')}>Sign in</button>
      <button class:on={mode === 'register'} onclick={() => switchMode('register')}>Create account</button>
      <button class:on={mode === 'contribute'} onclick={() => switchMode('contribute')}>Add a profile</button>
      <button class:on={mode === 'claim'} onclick={() => switchMode('claim')}>Claim</button>
    </div>

    {#if err}<p class="msg msg-err">{err}</p>{/if}

    <form onsubmit={submit}>
      {#if mode === 'contribute'}
        <label>
          Link
          <input
            type="url"
            bind:value={form.url}
            placeholder="https://allmylinks.com/you"
            autocomplete="url"
            required
          />
        </label>
        <label style="margin-top:10px">
          Display name
          <input bind:value={form.display_name} placeholder="Your Name" maxlength="60" />
        </label>
        <label style="margin-top:10px">
          Vertical
          <select bind:value={form.vertical}>
            <option value="">Auto — read it from the link</option>
            {#each ordered as v (v.slug)}<option value={v.slug}>{v.label}{v.nsfw ? ' (adult)' : ''}</option>{/each}
          </select>
        </label>
        <label style="margin-top:10px">
          Password <span class="dim xs">(optional — lets you manage this profile yourself)</span>
          <input
            type="password"
            bind:value={form.password}
            autocomplete="new-password"
            minlength="8"
            placeholder="8+ characters"
          />
        </label>
        <label style="margin-top:10px">
          One line about you
          <input bind:value={form.bio} maxlength="600" placeholder="What you make, in a sentence." />
        </label>
      {:else if mode === 'claim'}
        <label>
          Handle
          <input
            bind:value={form.handle}
            placeholder="the profile's @handle"
            autocomplete="off"
            onblur={lookupToken}
            required
          />
        </label>
        {#if claimToken}
          <p class="sm" style="margin:10px 0 0">
            Put this in your Bluesky bio, then come back:
          </p>
          <pre>orbital-verify:{claimToken}</pre>
        {:else if claimLooked}
          <p class="xs dim" style="margin:10px 0 0">
            That handle is not waiting for a claimant (it may be claimed already, or not exist).
          </p>
        {/if}
        <label style="margin-top:10px">
          Bluesky handle
          <input bind:value={form.bsky_handle} placeholder="you.bsky.social" required />
        </label>
        <label style="margin-top:10px">
          Password
          <input
            type="password"
            bind:value={form.password}
            autocomplete="new-password"
            minlength="12"
            placeholder="12+ characters"
            required
          />
        </label>
      {:else}
      <label>
        Handle
        <input bind:value={form.handle} placeholder="yourname" autocomplete="username" required />
      </label>
      <label style="margin-top:10px">
        Password
        <input
          type="password"
          bind:value={form.password}
          autocomplete={mode === 'login' ? 'current-password' : 'new-password'}
          minlength="8"
          required
        />
      </label>
      {/if}

      {#if mode === 'register'}
        <label style="margin-top:10px">
          Display name
          <input bind:value={form.display_name} placeholder="Your Name" maxlength="60" />
        </label>
        <label style="margin-top:10px">
          Vertical
          <select bind:value={form.vertical}>
            {#each ordered as v (v.slug)}<option value={v.slug}>{v.label}{v.nsfw ? ' (adult)' : ''}</option>{/each}
          </select>
        </label>
        <label style="margin-top:10px">
          One line about you
          <input bind:value={form.bio} maxlength="600" placeholder="What you make, in a sentence." />
        </label>
      {/if}

      <button class="btn" style="width:100%;margin-top:14px" disabled={busy}>
        {busy
          ? 'Working…'
          : mode === 'login'
            ? 'Sign in'
            : mode === 'register'
              ? 'Create my profile'
              : mode === 'claim'
                ? 'Claim it'
                : 'Add it'}
      </button>
    </form>

    <p class="xs dim" style="margin:14px 0 0">
      Password, not a social login: no third party sits between you and your page.
      Adult profiles are never shown in SFW rankings or SFW search.
    </p>
    {/if}
  </div>
</div>
