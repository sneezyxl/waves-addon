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
  return word.toLowerCase().replace(/[^a-z']/g, '').replace(/e\b/g, '').match(/[aeiouy]+/g)?.length || 1
}

const SHORT_WORDS = new Set(['a','an','the','to','of','in','on','at','and','or','but','for','i','it','is','my','me','you','your','we','be','so','do','im',"i'm"])

// How long one word takes relative to others, from simple English phonetics.
function weight(word) {
  const bare = word.toLowerCase().replace(/[^a-z']/g, '')
  let w = syllables(word)
  if (SHORT_WORDS.has(bare)) w *= .6
  // Long vowels and diphthongs hold; unstressed endings are quick.
  w += .3 * (bare.match(/igh|oo|ee|ou|ow|ay|ey|ie|oa|ai|ea/g)?.length || 0)
  if (/(er|en|ing|ly)$/.test(bare) && w > 1) w -= .15
  if (/[!?]$/.test(word)) w *= 1.2
  return w
}

// A pause after the word, in syllables, from its punctuation.
function rest(word) {
  if (/(\.\.\.|…|—|–| -)$/.test(word)) return 1
  if (/[;:]$/.test(word)) return .7
  if (/[,.]$/.test(word)) return .5
  return 0
}

// Typical time per syllable for a song, from its timed lines: the median of
// (gap to the next line / syllables in the line). Rap is fast, ballads slow.
// Only lines whose next line has a real start count: Spotify can place every
// upcoming line at the song's end until it reaches it. Without enough of
// them, assume a brisk 230 ms (Avalon's verses run about that).
function songPace(lines, duration) {
  const rates = []
  lines.forEach((line, i) => {
    const end = lines[i+1]?.startMs
    const count = line.text.split(/\s+/).filter(Boolean).reduce((n, w) => n + syllables(w), 0)
    if (count && end > line.startMs && end < duration && end - line.startMs < 10000) rates.push((end - line.startMs) / count)
  })
  if (rates.length < 3) return 230
  rates.sort((a, b) => a - b)
  return Math.max(140, Math.min(450, rates[Math.floor(rates.length / 2)]))
}

// Start and end of each word within a line, in ms from the line start.
// `pace` is ms per syllable for the song. The words get the time singing would
// take; leftover time before the next line (a beat break) leaves the line lit
// instead of crawling the last word across silence.
function estimateCues(words, duration, pace = 300) {
  const weights = words.map(weight)
  const total = weights.reduce((a, b) => a + b, 0)
  const lineRate = duration / Math.max(1, words.reduce((n, w) => n + syllables(w), 0))
  const fast = lineRate < pace * .8
  // Singers stretch the end of a line, less so in fast bars.
  weights[weights.length - 1] *= fast ? 1.1 : 1.8
  const rests = words.map((w, i) => i === words.length - 1 ? 0 : rest(w) * (fast ? .5 : 1))
  const units = weights.reduce((a, b) => a + b, 0) + rests.reduce((a, b) => a + b, 0)
  // Sing at about the song's pace, never past the line's slot.
  const sung = Math.min(duration * .85, Math.max(400, (total + 1) * pace * 1.15))
  const unit = sung / units
  const starts = [], ends = []
  let t = 0
  words.forEach((_, i) => {
    starts.push(Math.round(t))
    t += weights[i] * unit
    ends.push(Math.round(t))
    t += rests[i] * unit
  })
  return {starts, ends}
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
  let wordMode = !sampleCues, playing = false, activeRow, starts, ends, frame = 0, lineStart, lineEnd, pace = 300
  // Playback clock for the word fill: the position at a tick and when it arrived.
  let clockMs = 0, clockAt = 0, lastTick = 0, lastPaint = 0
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

  function paintWords(time, continuous) {
    for (let i = 0; i < activeRow.children.length; i++) {
      const fraction = (time - starts[i]) / Math.max(1, ends[i] - starts[i])
      const fill = continuous ? Math.max(0, Math.min(1, fraction)) : Number(fraction >= 0)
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
    const real = Array.isArray(line?.parts) && line.partsEstimated !== true
    const description = !wordMode ? 'Line timing' : sample ? 'Sample cues' : real ? 'Word timing' : 'Estimated timing'
    if (label.textContent !== description) label.textContent = description
    if (!wordMode || lyrics.hidden || !line || !row?.matches('p') ||
        panel.hidden || ['banner','art'].includes(document.documentElement.dataset.layout)) {
      stopFill()
      clearWords()
      return
    }
    // The Windows host can correct timestamps in place without replacing the rows.
    const end = lines[current+1]?.startMs ?? Number(seek.max)
    if (activeRow !== row || lineStart !== line.startMs || lineEnd !== end || row.dataset.parts !== String(real)) {
      clearWords()
      lineStart = line.startMs
      lineEnd = end
      const chunks = line.text.split(/(\s+)/)
      const words = chunks.filter(part => part && !/^\s+$/.test(part))
      if (!words.length || end <= lineStart || row.textContent !== line.text) { stopFill(); return }
      // Word times from the host (LRCLIB word sync) when they cover these words.
      const parts = real && line.parts.length === words.length && line.parts.every(p => Number.isFinite(p.startMs))
      let cue
      if (sample) {
        if (sample.length !== words.length + 1) { stopFill(); return }
        cue = {starts: sample.slice(0, -1), ends: sample.slice(1)}
      } else if (parts) {
        const at = line.parts.map(p => p.startMs - lineStart)
        const close = Math.min(end, line.endMs ?? end) - lineStart
        cue = {starts: at, ends: at.map((t, i) => at[i+1] ?? close)}
      } else {
        // Line times can be revised in place, so measure the pace again here.
        pace = songPace(lines, Number(seek.max))
        cue = estimateCues(words, end - lineStart, pace)
      }
      starts = cue.starts.map(t => Math.min(lineStart + t, end))
      ends = cue.ends.map(t => Math.min(lineStart + t, end))
      // A word lights up about as fast as it's sung, then stays lit through a held
      // note or a pause, instead of crawling until the next word starts.
      if (!sample) ends = ends.map((e, i) => Math.min(e, starts[i] + 90 + 130 * syllables(words[i])))
      row.dataset.parts = String(real)
      // A soft edge hides estimate errors; real word times get a crisp one.
      row.style.setProperty('--soft', parts ? '.04' : '.14')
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
    if (time < ends.at(-1)) frame = requestAnimationFrame(animate)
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
    pace = songPace(lines, Number(seek.max))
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
