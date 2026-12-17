function theme(rgb) {
  const linear = rgb.map(v => ((v / 255 + .055) / 1.055) ** 2.4)
  const light = .2126 * linear[0] + .7152 * linear[1] + .0722 * linear[2] > .18
  const paper = rgb.map(v => Math.round(v * .65 + (light ? 89 : 0)))
  return {paper: 'rgb(' + paper.join(',') + ')', ink: light ? 'black' : 'white'}
}

function clock(ms) {
  return Math.floor(ms / 60000) + ':' + String(Math.floor(ms / 1000) % 60).padStart(2,'0')
}

function makePlayer(send) {
  const get = selector => document.querySelector(selector)
  const panel = get('main'), cover = get('img'), lyrics = get('#lyrics')
  const seek = get('input'), play = get('#play'), expand = get('#expand')
  let trackId, lines = [], current = -2, dragging = false

  function paint(rgb) {
    const {paper, ink} = theme(rgb)
    panel.style.setProperty('--paper', paper)
    panel.style.setProperty('--ink', ink)
  }

  function artwork(url) {
    paint([50,80,102])
    cover.hidden = !url
    if (!url) return cover.removeAttribute('src')
    cover.onerror = () => { cover.hidden = true }
    cover.onload = () => {
      const canvas = document.createElement('canvas')
      canvas.width = canvas.height = 1
      const ctx = canvas.getContext('2d')
      ctx.drawImage(cover,0,0,1,1)
      try {
        paint(Array.from(ctx.getImageData(0,0,1,1).data.slice(0,3)))
      } catch {
        // Remote art may be displayable but block pixel sampling.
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
