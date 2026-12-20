function theme(rgb) {
  const linear = rgb.map(v => ((v / 255 + .055) / 1.055) ** 2.4)
  const light = .2126 * linear[0] + .7152 * linear[1] + .0722 * linear[2] > .18
  const paper = rgb.map(v => Math.round(v * .65 + (light ? 89 : 0)))
  return {rgb:paper, paper: 'rgb(' + paper.join(',') + ')', ink: light ? 'black' : 'white'}
}

function clock(ms) {
  return Math.floor(ms / 60000) + ':' + String(Math.floor(ms / 1000) % 60).padStart(2,'0')
}

// Sung time follows syllables more than letters: "strength" is one beat,
// "ever" is two. Count vowel groups.
function syllables(word) {
  return word.toLowerCase().replace(/e\b/g, '').match(/[aeiouy]+/g)?.length || 1
}

function estimateCues(words, duration) {
  // Letters are a light tiebreak between words with the same syllable count.
  const weights = words.map(word => syllables(word) + Math.sqrt(word.length) / 4)
  // Leave room for a breath. A long instrumental break shouldn't stretch a word.
  const total = weights.reduce((a,b) => a+b, 0)
  // Spotify can use the track end for every upcoming line until it observes
  // the next highlight. Limit those open-ended estimates to a few words/sec.
  const end = Math.min(duration * .85, total * 520, 900 + words.length * 330)
  let elapsed = 0
  return [0, ...weights.map(weight => Math.round(end * (elapsed += weight) / total))]
}

function makePlayer(send, drawScene = null, sampleCues = null) {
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

  const styleBar = get('#lyric-style')
  const [classic, karaoke] = styleBar.querySelectorAll('button')
  const label = styleBar.querySelector('small')
  const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)')
  let wordMode = !sampleCues, playing = false, activeRow, frame = 0, lineStart, lineEnd
  // Playback clock for the word fill: the position at a tick and when it arrived.
  let clockMs = 0, clockAt = 0, lastTick = 0, lastPaint = 0
  // Syllable starts for the active line. On Windows, Waves hears when each sung
  // syllable starts in Spotify's audio: a heard start replaces the estimate, and
  // a held note keeps the next syllable waiting until the singer moves on.
  let syl = [], rhythm = [], wordFirst = [], heard = 0, sylEnd = 0, waitSince = 0
  const voice = {track: null, at: -Infinity, voiced: false}
  const following = () => voice.track === trackId && performance.now() - voice.at < 10000
  if (!sampleCues) {
    try { wordMode = localStorage.getItem('waves.lyrics.style') !== 'classic' } catch {}
  }

  function selectStyle(enabled, remember = true) {
    wordMode = enabled
    classic.setAttribute('aria-pressed', String(!enabled))
    karaoke.setAttribute('aria-pressed', String(enabled))
    if (remember && !sampleCues) {
      try { localStorage.setItem('waves.lyrics.style', enabled ? 'karaoke' : 'classic') } catch {}
    }
    syncWords(seek.valueAsNumber)
  }
  classic.onclick = () => selectStyle(false)
  karaoke.onclick = () => selectStyle(true)
  selectStyle(wordMode, false)

  function clearWords() {
    stopFill()
    if (activeRow) activeRow.textContent = activeRow.textContent
    activeRow = null
  }

  // Lay the remaining syllables out from `from` in their estimated rhythm,
  // squeezed if needed so the line still finishes before the next one.
  function shiftFrom(j, from) {
    if (j >= syl.length) { sylEnd = Math.max(from, syl.at(-1) ?? from); return }
    let total = 0
    for (let k = j; k < syl.length; k++) total += rhythm[k]
    const scale = Math.min(1, Math.max(0, lineEnd - from) / Math.max(1, total))
    let t = from
    for (let k = j; k < syl.length; k++) { syl[k] = t; t += rhythm[k] * scale }
    sylEnd = Math.min(t, lineEnd)
    waitSince = 0
  }

  function hearOnset(t) {
    if (!activeRow || heard >= syl.length || t < lineStart - 200 || t > lineEnd) return
    // Far earlier than the next syllable could start: an instrument, not the voice.
    const early = Math.max(120, (heard ? rhythm[heard-1] : 300) * .6)
    if (t < syl[heard] - early) return
    syl[heard] = t
    heard++
    shiftFrom(heard, t + rhythm[heard-1])
  }

  // The estimate says the next syllable is due, but nobody has sung it yet.
  function hold(now) {
    if (!following() || heard >= syl.length || now <= syl[heard]) return
    waitSince ||= now
    const left = syl.length - heard
    // Silence for a while means a missed start, and the line must still fit.
    if ((!voice.voiced && now - waitSince > 400) || lineEnd - now < left * 90) {
      heard++
      waitSince = 0
      return
    }
    const since = waitSince
    shiftFrom(heard, now)
    waitSince = since
  }

  function paintWords(time, continuous) {
    if (continuous && playing && !dragging) hold(time)
    for (let i = 0; i < activeRow.children.length; i++) {
      let done = 0
      const first = wordFirst[i], last = wordFirst[i+1]
      for (let j = first; j < last; j++) {
        const end = j + 1 < syl.length ? syl[j+1] : sylEnd
        done += Math.max(0, Math.min(1, (time - syl[j]) / Math.max(1, end - syl[j])))
      }
      const fill = continuous ? done / (last - first) : Number(time >= syl[first])
      const word = activeRow.children[i]
      const value = Math.round(fill * 100) + '%'
      if (word.style.getPropertyValue('--fill') !== value) word.style.setProperty('--fill', value)
    }
  }

  function stopFill() { cancelAnimationFrame(frame); frame = 0 }

  function syncWords(ms) {
    const line = lines[current]
    const row = lyrics.children[current]
    const sample = sampleCues?.(Math.max(0, current))
    const description = !wordMode ? 'Line timing' : sample ? 'Sample cues' :
      following() ? 'Following the vocals' : 'Estimated timing'
    if (label.textContent !== description) label.textContent = description
    if (!wordMode || lyrics.hidden || !line || !row?.matches('p') ||
        panel.hidden || ['banner','art'].includes(document.documentElement.dataset.layout)) {
      stopFill()
      clearWords()
      return
    }
    // The Windows host can correct timestamps in place without replacing the rows.
    const end = lines[current+1]?.startMs ?? Number(seek.max)
    if (activeRow !== row || lineStart !== line.startMs || lineEnd !== end) {
      clearWords()
      lineStart = line.startMs
      lineEnd = end
      const chunks = line.text.split(/(\s+)/)
      const words = chunks.filter(part => part && !/^\s+$/.test(part))
      if (!words.length || end <= lineStart || row.textContent !== line.text) { stopFill(); return }
      const offsets = sample ?? estimateCues(words, end - lineStart)
      if (offsets.length !== words.length + 1) { stopFill(); return }
      const cues = offsets.map(t => Math.min(lineStart + t, end))
      syl = []
      wordFirst = []
      words.forEach((word, i) => {
        const n = sample ? 1 : syllables(word)
        wordFirst.push(syl.length)
        for (let k = 0; k < n; k++) syl.push(cues[i] + (cues[i+1] - cues[i]) * k / n)
      })
      wordFirst.push(syl.length)
      sylEnd = cues.at(-1)
      rhythm = syl.map((t, j) => (syl[j+1] ?? sylEnd) - t)
      heard = 0
      waitSince = 0
      activeRow = row
      row.replaceChildren(...chunks.map(part => {
        if (!part || /^\s+$/.test(part)) return part
        const span = document.createElement('span')
        span.textContent = part
        return span
      }))
    }
    const continuous = smooth.checked && !reducedMotion.matches
    const now = performance.now()
    lastTick = now
    // Ticks arrive about ten times a second and a little unevenly. Keep one steady
    // clock between them and only snap to a tick that disagrees by more than a
    // frame or two, so the fill glides instead of nudging back and forth.
    if (!frame || !playing || Math.abs(clockMs + now - clockAt - ms) > 60) { clockMs = ms; clockAt = now }
    if (!playing || dragging || !continuous) {
      stopFill()
      paintWords(ms, continuous)
      return
    }
    paintWords(clockMs + now - clockAt, true)
    if (!frame) frame = requestAnimationFrame(animate)
  }

  // One frame loop per active line. It stops when ticks stop, so a stalled host
  // freezes the fill instead of racing ahead.
  function animate(now) {
    frame = 0
    if (!activeRow?.isConnected || !playing || now - lastTick > 400) return
    const time = clockMs + now - clockAt
    // About 30 redraws a second looks just as smooth for a text fill and halves
    // the painting work. Whole percents skip redraws when nothing moved.
    if (now - lastPaint >= 32) { lastPaint = now; paintWords(time, true) }
    if (time < (following() ? lineEnd : sylEnd)) frame = requestAnimationFrame(animate)
  }

  function position(ms, force = false) {
    seek.value = ms
    seek.style.setProperty('--progress', (100 * ms / (+seek.max || 1)) + '%')
    get('footer span').textContent = clock(ms)
    seek.setAttribute('aria-valuetext', clock(ms) + ' of ' + clock(+seek.max))
    const index = lines.findLastIndex(line => line.startMs <= ms)
    if (index === current && !force) return syncWords(ms)
    lyrics.children[current]?.removeAttribute('aria-current')
    current = index
    const row = lyrics.children[index]
    if (row) row.setAttribute('aria-current','true')
    syncWords(ms)
    if (!lyrics.hidden) lyrics.scrollTo({
      top: row ? lyrics.scrollTop + row.getBoundingClientRect().top -
        lyrics.getBoundingClientRect().top + (row.offsetHeight - lyrics.clientHeight)/2 : 0,
      behavior: force || matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth'
    })
  }

  function setLines(value) {
    lines = value
    styleBar.hidden = !lines.length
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
      if (type === 'voice_activity') {
        voice.track = trackId
        voice.at = performance.now()
        voice.voiced = p.voiced
        p.onsetsMs.forEach(hearOnset)
      }
      if (type === 'timeline_tick') {
        playing = p.playing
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
