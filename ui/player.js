function theme(rgb) {
  const linear = rgb.map(v => ((v / 255 + .055) / 1.055) ** 2.4)
  const light = .2126 * linear[0] + .7152 * linear[1] + .0722 * linear[2] > .18
  const paper = rgb.map(v => Math.round(v * .65 + (light ? 89 : 0)))
  return {rgb:paper, paper: 'rgb(' + paper.join(',') + ')', ink: light ? 'black' : 'white'}
}

function clock(ms) {
  return Math.floor(ms / 60000) + ':' + String(Math.floor(ms / 1000) % 60).padStart(2,'0')
}

function makePlayer(send, drawScene = null) {
  const get = selector => document.querySelector(selector)
  const panel = get('main'), cover = get('img'), lyrics = get('#lyrics')
  const seek = get('input'), play = get('#play'), expand = get('#expand')
  let trackId, lines = [], current = -2, dragging = false

  const settings = get('#settings'), appearance = get('#appearance')
  const modes = [...get('#themes').children]
  const density = get('#density'), frost = get('#frost')
  const opacity = get('#opacity'), contrast = get('#contrast'), smooth = get('#smooth')
  const surface = get('#surface'), scene = get('#scene')
  const preview = !!drawScene
  get('#themes [value=game]').hidden = !preview
  get('#scene-row').hidden = !preview
  let sample = [16,18,21]
  const systemDark = matchMedia('(prefers-color-scheme: dark)')
  const key = 'waves.appearance.v1'
  let mode = 'album', palette = theme([50,80,102])
  try {
    const prefs = JSON.parse(localStorage.getItem(key))
    if (modes.some(button => !button.hidden && button.value === prefs?.mode)) mode = prefs.mode
    if (Number.isFinite(prefs?.density)) density.value = prefs.density
    if (Number.isFinite(prefs?.opacity)) opacity.value = prefs.opacity
    contrast.checked = prefs?.contrast !== false
    smooth.checked = prefs?.smooth !== false
  } catch { /* Embedded pages may have no persistent storage. */ }

  function applyAppearance() {
    const effective = mode === 'system' ? (systemDark.matches ? 'dark' : 'light') : mode
    let {paper, ink} = effective === 'album' ? palette : effective === 'light'
      ? {paper:'#f6f7fa',ink:'#151820'} : {paper:'#14171e',ink:'#f8f9fc'}
    const layered = mode === 'glass' || mode === 'game'
    const alpha = opacity.valueAsNumber / 100
    const adaptive = theme(sample)
    const tint = mode === 'game' ? adaptive.paper : '#253747'
    if (layered) {
      // Estimate the visible color after compositing the tint over the scene.
      const rgb = mode === 'game' ? adaptive.rgb : [35,42,52]
      const visible = sample.map((v,i) => v*(1-alpha) + rgb[i]*alpha)
      ink = contrast.checked ? theme(visible).ink : 'white'
      paper = ink === 'black' ? '#f6f7fa' : '#14171e'
      panel.style.setProperty('--halo',ink === 'black' ? '#ffffffb0' : '#000c')
    }
    surface.hidden = get('#effects').hidden = !layered
    if (preview) get('#scenery').hidden = !layered
    surface.style.opacity = alpha
    panel.style.setProperty('--surface',tint)
    panel.classList.toggle('smooth',smooth.checked)
    panel.dataset.theme = effective
    panel.style.setProperty('--paper', paper)
    panel.style.setProperty('--ink', ink)
    for (const button of modes) button.setAttribute('aria-pressed',String(button.value === mode))
    get('#glass-options').hidden = mode !== 'glass'
    frost.hidden = mode !== 'glass' || cover.hidden
    if (!frost.hidden && frost.src !== cover.src) frost.src = cover.src
    for (const slider of [density,opacity]) {
      const percent = slider.value + '%'
      slider.nextElementSibling.value = percent
      slider.style.setProperty('--progress',percent)
      slider.setAttribute('aria-valuetext',percent)
    }
    // Keep a minimum tint so white text stays legible over bright covers.
    panel.style.setProperty('--tint',String(.62 + density.valueAsNumber * .0035))
  }
  function saveAppearance() {
    applyAppearance()
    try {
      localStorage.setItem(key,JSON.stringify({mode,density:density.valueAsNumber,
        opacity:opacity.valueAsNumber,contrast:contrast.checked,smooth:smooth.checked}))
    } catch { /* Retain the current session's selection. */ }
  }
  settings.onclick = () => {
    appearance.hidden = !appearance.hidden
    settings.setAttribute('aria-expanded',String(!appearance.hidden))
    if (!appearance.hidden) get('#themes [aria-pressed=true]').focus()
  }
  appearance.onkeydown = event => {
    if (event.key === 'Escape') {
      settings.click()
      settings.focus()
    }
  }
  for (const button of modes) button.onclick = () => {
    mode = button.value
    saveAppearance()
  }
  for (const control of [density,opacity,contrast,smooth]) control.oninput = saveAppearance
  if (preview) {
    scene.onchange = () => {
      sample = drawScene(scene.value)
      applyAppearance()
    }
    scene.onchange()
    let pending
    window.addEventListener('resize',() => {
      clearTimeout(pending)
      pending = setTimeout(scene.onchange,180)
    })
  }
  systemDark.addEventListener('change',applyAppearance)
  applyAppearance()

  function paint(rgb) {
    palette = theme(rgb)
    applyAppearance()
  }

  function artwork(url) {
    cover.hidden = true
    paint([50,80,102])
    if (!url) return cover.removeAttribute('src')
    cover.onerror = () => { cover.hidden = true }
    cover.onload = () => {
      cover.hidden = false
      const canvas = document.createElement('canvas')
      canvas.width = canvas.height = 1
      const ctx = canvas.getContext('2d')
      ctx.drawImage(cover,0,0,1,1)
      try {
        paint(Array.from(ctx.getImageData(0,0,1,1).data.slice(0,3)))
      } catch {
        // Remote art may be displayable but block pixel sampling.
        applyAppearance()
      }
    }
    cover.src = url
  }

  function position(ms, force = false) {
    seek.value = ms
    seek.style.setProperty('--progress', (100 * ms / (+seek.max || 1)) + '%')
    get('footer span').textContent = clock(ms)
    seek.setAttribute('aria-valuetext', clock(ms) + ' of ' + clock(+seek.max))
    const index = lines.findLastIndex(line => line.startMs <= ms)
    if (index === current && !force) return
    lyrics.children[current]?.removeAttribute('aria-current')
    current = index
    const row = lyrics.children[index]
    if (row) row.setAttribute('aria-current','true')
    if (!lyrics.hidden) lyrics.scrollTo({
      top: row ? lyrics.scrollTop + row.getBoundingClientRect().top -
        lyrics.getBoundingClientRect().top + (row.offsetHeight - lyrics.clientHeight)/2 : 0,
      behavior: force || matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth'
    })
  }

  function setLines(value) {
    lines = value
    lyrics.replaceChildren(...lines.map(line => {
      const row = document.createElement('p')
      row.textContent = line.text
      return row
    }))
    if (!lines.length) lyrics.textContent = 'No synced lyrics available'
    position(+seek.value, true)
  }

  function receive({type,payload:p}) {
    if (type === 'track_updated') {
      const changed = p.trackId !== trackId
      trackId = p.trackId
      for (const field of ['title','artist','album']) {
        const el = get(field === 'title' ? 'h1' : '#' + field)
        el.textContent = el.title = p[field]
      }
      artwork(p.artworkUrl)
      seek.max = p.durationMs
      get('footer span:last-child').textContent = clock(p.durationMs)
      if (changed) {
        dragging = false
        seek.value = 0
        setLines([])
        receive({type:'timeline_tick',payload:{trackId,positionMs:0,playing:false}})
      }
    } else if (p.trackId === trackId) {
      if (type === 'lyrics_updated') setLines(p.lines)
      if (type === 'timeline_tick') {
        if (!dragging) position(p.positionMs)
        play.ariaLabel = play.title = p.playing ? 'Pause' : 'Play'
        play.querySelector('path').setAttribute('d', p.playing ?
          'M6 4h4v16H6zM14 4h4v16h-4z' : 'M6 3l15 9-15 9z')
      }
    }
  }

  expand.onclick = () => {
    lyrics.hidden = !lyrics.hidden
    expand.setAttribute('aria-expanded', String(!lyrics.hidden))
    expand.title = expand.ariaLabel = lyrics.hidden ? 'Show lyrics' : 'Hide lyrics'
    position(+seek.value,true)
  }
  for (const [id,type] of Object.entries({play:'player_toggle_play',prev:'player_prev',next:'player_next'})) {
    get('#'+id).onclick = () => send({type,payload:{}})
  }
  seek.oninput = () => { dragging = true; position(+seek.value) }
  seek.onpointercancel = seek.onblur = () => { dragging = false }
  seek.onchange = () => {
    dragging = false
    send({type:'player_seek',payload:{positionMs:+seek.value}})
  }
  return receive
}

if (typeof module !== 'undefined') module.exports = {clock,theme,makePlayer}
