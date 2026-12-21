(() => {
  const send = message => window.ipc.postMessage(message)
  const panel = document.querySelector('main')
  const waiting = document.querySelector('#waiting')
  const notice = document.querySelector('#notice')
  let timeout
  window.notify = text => {
    clearTimeout(timeout)
    notice.textContent = text
    notice.hidden = false
    timeout = setTimeout(() => { notice.hidden = true }, 3200)
  }
  const settings = document.querySelector('#settings')
  const appearance = document.querySelector('#appearance')
  const quit = document.createElement('button')
  quit.id = 'quitPlayer'
  quit.type = 'button'
  quit.textContent = 'Quit Waves'
  // LRCLIB permission, asked once and remembered. Waves never grants it on its own.
  // It gives exact line timing to Spotify's lyrics and is the backup when Spotify has none.
  const timing = document.createElement('button')
  timing.id = 'lrclibTiming'
  timing.type = 'button'
  timing.title = 'Send song title, artist, album and duration to LRCLIB for exact lyric timing'
  let allowed = false
  try { allowed = localStorage.getItem('waves.lrclib') === '1' } catch {}
  function allowLrclib(on) {
    allowed = on
    try { on ? localStorage.setItem('waves.lrclib','1') : localStorage.removeItem('waves.lrclib') } catch {}
    send(on ? 'lrclib:allow' : 'lrclib:deny')
    timing.textContent = 'Exact lyric timing (LRCLIB): ' + (on ? 'On' : 'Off')
    timing.setAttribute('aria-pressed', String(on))
  }
  timing.onclick = () => allowLrclib(!allowed)
  allowLrclib(allowed)
  // One-song karaoke timing benchmark (see "Timing benchmark" below).
  const benchButton = document.createElement('button')
  benchButton.id = 'timingBench'
  benchButton.type = 'button'
  benchButton.textContent = 'Record timing benchmark'
  benchButton.title = 'For one song: log when each word lights up and how loud the vocals are, then save a file'
  appearance.append(timing, benchButton, quit)
  quit.onclick = document.querySelector('#quitWaiting').onclick = () => send('close')

  // Waves Dev updates (core/rust/src/update.rs): a section in Settings and a Restart / Later bar.
  const updates = document.createElement('section')
  updates.id = 'updates'
  updates.setAttribute('aria-label', 'Updates')
  updates.innerHTML = '<label><input type="checkbox">Get new builds automatically</label>' +
    '<div class="build"><span></span><button type="button" data-u="check">Check now</button></div>' +
    '<button type="button" class="back" data-u="previous" hidden>Go back a build</button>'
  appearance.insertBefore(updates, quit)
  const updateText = updates.querySelector('.build span')
  const updateToggle = updates.querySelector('input')
  const back = updates.querySelector('.back')
  const bar = document.createElement('div')
  bar.id = 'updateBar'
  bar.setAttribute('role', 'alert')
  bar.hidden = true
  bar.innerHTML = '<span></span><button type="button" data-u="restart">Restart</button>' +
    '<button type="button" data-u="later">Later</button>'
  document.body.append(bar)
  updateToggle.onchange = () => send(updateToggle.checked ? 'update:on' : 'update:off')
  for (const b of document.querySelectorAll('#updates [data-u=check], #updateBar button')) {
    b.onclick = () => {
      if (b.dataset.u === 'restart' || b.dataset.u === 'later') bar.hidden = true
      send('update:' + b.dataset.u)
    }
  }
  // Going back restarts Waves, so it takes a second press within a few seconds.
  let backTimer
  const resetBack = () => { clearTimeout(backTimer); delete back.dataset.armed; back.textContent = 'Go back a build' }
  back.onclick = () => {
    if (!back.dataset.armed) {
      back.dataset.armed = ''
      back.textContent = 'Press again to restart on the previous build'
      backTimer = setTimeout(resetBack, 4000)
      return
    }
    resetBack()
    back.disabled = true
    send('update:previous')
  }
  window.updateState = s => {
    updateText.textContent = 'Build ' + s.build + (s.note ? ' · ' + s.note : '')
    updateToggle.checked = s.on
    updateToggle.disabled = s.local
    updates.querySelector('[data-u=check]').hidden = !s.on || s.local
    back.hidden = !s.previous
    back.disabled = false
    bar.firstChild.textContent = 'Update ready · ' + s.ready
    bar.hidden = !s.ready
  }

  settings.addEventListener('click', () => {
    settings.title = appearance.hidden ? 'Appearance settings' : 'Done'
    settings.setAttribute('aria-label', settings.title)
  })

  // Measure content independently of the current viewport height to allow shrinking.
  // The lyrics pane absorbs any height the person adds by resizing, so measure it at its
  // base height and tell core whether there is a pane that can grow.
  const lyricsPane = document.querySelector('#lyrics')
  let lastLayout = '', extra = 0, libraryExtra = 0
  const playerBox = document.querySelector('#player')
  const seekBar = document.querySelector('#player > input')
  // The player's shape follows the window width (see host.css). A banner is one line tall.
  const shapeFor = width => width >= 720 ? 'banner' : width >= 520 ? 'wide' : width < 360 ? 'compact' : 'card'
  // idle: core's automatic artwork tile (see "Idle and hover" below), separate from the
  // person's own triple-click choice.
  let artworkOnly = false, expanded = false, idle = false
  const viewSwitch = document.createElement('button')
  viewSwitch.type = 'button'
  viewSwitch.id = 'playerView'
  viewSwitch.onclick = () => changeView(false)
  settings.after(viewSwitch)
  const measure = () => {
    const wide = innerWidth >= 720 && !artworkOnly && !idle && !panel.hidden && appearance.hidden && library.hidden && sound.hidden
    const singing = wide && !lyricsPane.hidden
    if (wide && /[ns]/.test(resizing)) {
      // Height moves between a line, a short transcript and the full player.
      expanded = innerHeight >= (singing ? 384 : 216)
    }
    const shape = (artworkOnly || idle) && !panel.hidden ? 'art' :
      innerWidth >= 720 && (expanded || !appearance.hidden) ? 'wide' : shapeFor(innerWidth)
    if (document.documentElement.dataset.layout !== shape) document.documentElement.dataset.layout = shape
    const banner = shape === 'banner' && !panel.hidden
    viewSwitch.hidden = !wide
    const strip = singing && banner
    const transcript = strip && innerHeight >= 144
    document.documentElement.toggleAttribute('data-wide-player', wide)
    document.documentElement.toggleAttribute('data-strip', strip && !transcript)
    const wasTranscript = document.documentElement.hasAttribute('data-transcript')
    document.documentElement.toggleAttribute('data-transcript', transcript)
    if (strip && !transcript) paintPager()
    if (transcript && !wasTranscript || !strip && wasTranscript && !lyricsPane.hidden) requestAnimationFrame(centerLine)
    if (banner && !sound.hidden) {
      sound.style.setProperty('--slot-left', titleBox.offsetLeft + 'px')
      sound.style.setProperty('--slot-width', titleBox.offsetWidth + 'px')
    }
    const label = banner ? 'Expand player' : 'Use slim bar'
    if (viewSwitch.title !== label) {
      viewSwitch.title = viewSwitch.ariaLabel = label
      viewSwitch.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="' + (banner ? 4 : 9) + '" width="18" height="' + (banner ? 16 : 6) + '" rx="2"/></svg>'
    }
    if (resizing) showDimension(resizing)
    const card = panel.hidden ? waiting : panel
    const content = panel.hidden ? document.querySelector('#quitWaiting') : playerBox
    const flexible = shape !== 'art' && !banner && !panel.hidden && appearance.hidden
    const browsing = (flexible || banner) && !library.hidden
    const grow = flexible && !browsing && !lyricsPane.hidden
    // Only the banner timeline extends beyond the flow box. Never walk
    // hundreds of result and lyric nodes on every resize frame.
    let lowest = content.getBoundingClientRect().bottom
    if (banner) lowest = Math.max(lowest, seekBar.getBoundingClientRect().bottom)
    if (banner && browsing) lowest = library.getBoundingClientRect().bottom
    const bottom = lowest - card.getBoundingClientRect().top
    const height = Math.max(banner ? 74 : 228, Math.ceil(bottom + parseFloat(getComputedStyle(card).paddingBottom) - (browsing ? libraryExtra : grow ? extra : 0)))
    fitLyrics(grow, height)
    const next = browsing ? Math.max(-80, Math.floor(innerHeight - height)) : 0
    if (next !== libraryExtra) {
      libraryExtra = next
      document.documentElement.style.setProperty('--library-extra', next + 'px')
    }
    const layout = shape === 'art' ? '88:0:art' : height + ':' + (browsing ? 2 : singing ? 3 : wide ? 4 : grow ? 1 : 0)
    if (layout !== lastLayout) {
      lastLayout = layout
      send('height:' + layout)
    }
  }
  // Give the lyrics pane whatever room the window has beyond the measured content.
  // The pane can also shrink to about 60 px before a drag closes it.
  const MIN_EXTRA = -116
  function fitLyrics(grow, natural) {
    const next = grow ? Math.max(MIN_EXTRA, Math.floor(innerHeight - natural)) : 0
    if (next !== extra) {
      extra = next
      document.documentElement.style.setProperty('--lyrics-extra', next + 'px')
    }
  }
  // The WebView can report the same resize through both event sources.
  // Explicit measurements on release and mode changes stay synchronous.
  let pendingMeasure = 0
  function queueMeasure() {
    if (pendingMeasure) return
    pendingMeasure = requestAnimationFrame(() => {
      pendingMeasure = 0
      measure()
    })
  }
  const observer = new ResizeObserver(queueMeasure)
  for (const el of [waiting, document.querySelector('#player'), appearance]) observer.observe(el)
  addEventListener('resize', queueMeasure)

  // The page covers the whole window, so Windows never sees the pointer on its border.
  // Edge zones hand resizing to core, which runs the native sizing loop.
  // Straight edges adjust one dimension. A free corner adjusts both.
  const EDGE = 10
  const grip = document.createElement('div')
  grip.id = 'moveGrip'
  grip.title = 'Drag to move Waves · Hold Alt to avoid snapping'
  panel.append(grip)
  for (const side of ['w','e','s','n']) {
    const handle = document.createElement('div')
    handle.className = 'sizeGrip'
    handle.dataset.side = side
    handle.title = side === 'w' || side === 'e' ? 'Drag to change width' : 'Drag to change height or switch player layout'
    panel.append(handle)
  }
  const dimension = document.createElement('div')
  dimension.id = 'resizeHint'
  dimension.setAttribute('aria-hidden','true')
  panel.append(dimension)
  let resizing = '', flush = ''
  function showDimension(edge) {
    const horizontal = edge === 'w' || edge === 'e'
    const mode = document.documentElement.dataset.layout
    const view = !library.hidden ? (mode === 'banner' ? 'Library' : innerWidth >= 800 ? 'Two columns' : 'Stacked') :
      !lyricsPane.hidden ? 'Lyrics' : !appearance.hidden ? 'Settings' : !sound.hidden ? 'Volume' :
      mode === 'banner' ? 'Slim bar' : 'Player'
    const name = !lyricsPane.hidden && mode === 'banner' ? (innerHeight < 144 ? 'Lyric strip' : 'Transcript') : view
    const hint = (edge.length === 2 ? innerWidth + ' × ' + innerHeight :
      (horizontal ? 'Width ' + innerWidth : 'Height ' + innerHeight)) + ' · ' + name
    if (dimension.textContent !== hint) dimension.textContent = hint
    document.documentElement.dataset.edge = edge
  }
  function edgeAt(x, y) {
    if (artworkOnly || idle) return ''
    if (y < 16 && Math.abs(x - innerWidth / 2) < 32) return ''
    const tall = !panel.hidden && appearance.hidden && sound.hidden && (innerWidth >= 720 || !library.hidden || !lyricsPane.hidden)
    const dx = Math.min(x, innerWidth - x), dy = Math.min(y, innerHeight - y)
    const h = x < innerWidth / 2 ? 'w' : 'e'
    const v = y < innerHeight / 2 ? 'n' : 's'
    const corner = tall && dx <= 18 && dy <= 18
    const width = (corner || dx <= EDGE) && !flush.includes(h)
    const height = tall && (corner || dy <= EDGE) && !flush.includes(v)
    if (width && height) return v + h
    if (width) return h
    return height ? v : ''
  }
  window.endResize = () => {
    // A native sizing loop can coalesce WebView resize notifications.
    if (resizing) measure()
    resizing = ''
    delete document.documentElement.dataset.edge
  }
  document.addEventListener('mousemove', event => {
    if (resizing && event.buttons) return
    if (resizing) {
      window.endResize()
      send('resize-end')
    }
    const edge = event.buttons || event.target.closest('button,input,select,textarea,#moveGrip') ? '' : edgeAt(event.clientX, event.clientY)
    if (edge && document.documentElement.dataset.edge !== edge) showDimension(edge)
    else if (!edge) delete document.documentElement.dataset.edge
  })
  document.addEventListener('mouseleave', () => { if (!resizing) window.endResize() })
  document.addEventListener('mousedown', event => {
    if (event.target.closest('button,input,select,textarea,#moveGrip')) return
    const edge = event.button === 0 && edgeAt(event.clientX, event.clientY)
    if (!edge) return
    event.preventDefault()
    event.stopImmediatePropagation()
    // Widening a card keeps the card. Switching to a bar is an explicit choice.
    if (innerWidth < 720 && edge.length === 1 && (edge === 'e' || edge === 'w')) expanded = true
    resizing = edge
    showDimension(edge)
    send('resize:' + edge)
  }, true)
  document.addEventListener('mousedown', event => {
    if (event.button !== 0 || event.target.closest('button,input,select,textarea,label,a,header img,#placeholder')) return
    if (event.target.matches('main,#player') && (event.clientY < EDGE || event.clientY >= innerHeight - EDGE)) return
    if (event.target.closest('header,#waiting,#moveGrip,footer') ||
        event.target.matches('main,#player,nav,.actions,.tools')) send('drag')
  })
  const get = selector => document.querySelector(selector)
  const expand = get('#expand'), lyrics = get('#lyrics')
  const speaker = get('#speaker'), sound = get('#sound'), level = get('#volume')
  const save = get('#save'), library = get('#library')
  const repeat = get('#repeat'), shuffle = get('#shuffle')
  const cover = get('header img')
  const placeholder = document.createElement('div')
  placeholder.id = 'placeholder'
  placeholder.setAttribute('aria-hidden','true')
  placeholder.textContent = '♫'
  cover.after(placeholder)

  // A native drag on mouse-down swallows clicks. Wait for movement on the artwork.
  let press, pendingDouble
  function changeView(tile) {
    const collapse = !tile && !artworkOnly && innerWidth >= 720 && root.dataset.layout === 'wide'
    expanded = !tile && !collapse && (artworkOnly || !expanded)
    artworkOnly = tile
    if (!sound.hidden) speaker.click()
    if (!library.hidden) save.click()
    if (!lyrics.hidden) send('reset-lyric-height')
    measure()
    fitTitles()
  }
  // Micro mode dial. On the artwork tile, a quick press and drag still moves Waves. Holding
  // still for HOLD opens the dial instead: a ring of actions around the outside of the tile, in
  // its own see-through window (core dial.rs). Swiping toward an action lights it up, and letting
  // go runs it; letting go without a swipe cancels. Only the person's own tile (triple-click)
  // takes the dial; idle mode opens the player on hover instead.
  // The actions, clockwise from the top. Add, remove or reorder entries here: the ring makes room
  // for any number (up to 12), and with no screen edge in the way the first sits straight up.
  // icon: an SVG path on a 24 px grid (solid), or a function giving one when the dial opens. The
  // play, next and previous icons are the player's own, so the dial matches its buttons and
  // play/pause shows what pressing it will do now.
  const playerIcon = (selector, fallback = 'M7 4v16l13-8z') => () => get(selector + ' path')?.getAttribute('d') || fallback
  const dialActions = [
    {id: 'play', icon: playerIcon('#play'), label: 'Play/pause', run: () => get('#play').click()},
    {id: 'next', icon: playerIcon('#next'), label: 'Next', run: () => get('#next').click()},
    // Spotify Desktop's own like button for this song (core like.rs); never un-likes.
    {id: 'like', icon: 'M12 21.4 10.6 20C5.4 15.4 2 12.3 2 8.5 2 5.4 4.4 3 7.5 3c1.7 0 3.4.8 4.5 2.1C13.1 3.8 14.8 3 16.5 3 19.6 3 22 5.4 22 8.5c0 3.8-3.4 6.9-8.6 11.5z',
      label: 'Like', run: () => current ? send('like:' + current.title) : notify('Nothing playing')},
    {id: 'prev', icon: playerIcon('#prev'), label: 'Previous', run: () => get('#prev').click()},
  ]
  const HOLD = 350, SWIPE = 24
  let hold, armed = false, picked = -1
  // Where core put each action on the ring (degrees clockwise from up). Until it answers, and
  // when there is no dial window, the actions are spread evenly.
  let ring = null
  const angles = () => ring && ring.length === dialActions.length ? ring : dialActions.map((_, i) => i * 360 / dialActions.length)
  window.dialRing = list => { ring = list }
  const tileMode = () => artworkOnly && root.dataset.layout === 'art'
  // The action the swipe points at: the nearest on the ring, if it is within half the spacing.
  // The lit action holds until the swipe is clearly nearer another (STICK degrees) or pulled
  // back toward the tile, so a wobbly hand doesn't flip between neighbours.
  const STICK = 10
  function pick(dx, dy, held = -1) {
    const distance = Math.hypot(dx, dy)
    if (distance < (held >= 0 ? SWIPE * 0.7 : SWIPE)) return -1
    const a = (Math.atan2(dx, -dy) * 180 / Math.PI + 360) % 360, list = angles()
    const gap = (x, y) => Math.abs(((x - y) % 360 + 540) % 360 - 180)
    let best = -1
    list.forEach((b, i) => { if (best < 0 || gap(a, b) < gap(a, list[best])) best = i })
    const spacing = list.length > 1 ? Math.min(...list.map((b, i) => gap(b, list[(i + 1) % list.length]))) : 360
    if (held >= 0 && held < list.length && gap(a, list[held]) <= gap(a, list[best]) + STICK &&
      gap(a, list[held]) <= Math.max(spacing / 2, 25) + STICK) return held
    return gap(a, list[best]) <= Math.max(spacing / 2, 25) ? best : -1
  }
  // The dial magnifies what the swipe points at. Moves are sent at most once a frame.
  let aim = null, aimFrame = 0
  function sendAim(dx, dy) {
    aim = [dx, dy]
    if (aimFrame) return
    aimFrame = requestAnimationFrame(() => {
      aimFrame = 0
      if (!armed || !aim) return
      const k = devicePixelRatio
      send('dial:aim:' + Math.round(aim[0] * k) + ',' + Math.round(aim[1] * k))
    })
  }
  function aimAt(dx, dy) {
    const i = pick(dx, dy, picked)
    sendAim(dx, dy)
    if (i === picked) return
    picked = i
    root.dataset.gesture = dialActions[i]?.id || 'armed'
    send('dial:pick:' + i)
  }
  function openDial(art) {
    armed = true
    picked = -1
    ring = null
    root.dataset.gesture = 'armed'
    // The header is the tile; the artwork inside may be mid-animation.
    const r = get('header').getBoundingClientRect(), k = devicePixelRatio
    send('dial:open:' + JSON.stringify({
      tile: [r.left * k, r.top * k, r.width * k, r.height * k],
      items: dialActions.map(({icon, label}) => ({icon: typeof icon === 'function' ? icon() : icon, label})),
    }))
  }
  function disarm(chosen = -1) {
    clearTimeout(hold)
    if (armed) send('dial:close:' + chosen)
    armed = false
    delete root.dataset.gesture
  }
  function act(i) {
    const action = dialActions[i]
    if (!action) return
    action.run()
    root.dataset.acted = action.id
    setTimeout(() => { if (root.dataset.acted === action.id) delete root.dataset.acted }, 420)
  }
  for (const art of [cover, placeholder]) {
    art.title = 'Drag to move · Hold, then swipe toward an action · Double-click for controls or banner · Triple-click for artwork only · B on tile for library'
    art.addEventListener('pointerdown', e => {
      if (e.button !== 0) return
      clearTimeout(pendingDouble)
      press = [e.clientX, e.clientY]
      if (e.isTrusted) art.setPointerCapture(e.pointerId)
      disarm()
      if (tileMode()) {
        send('dial:warm')
        hold = setTimeout(() => openDial(art), HOLD)
      }
    })
    art.addEventListener('pointermove', e => {
      if (!press || !(e.buttons & 1)) return
      const dx = e.clientX - press[0], dy = e.clientY - press[1]
      if (armed) {
        aimAt(dx, dy)
        return
      }
      if (Math.hypot(dx, dy) < 5) return
      disarm()
      press = null
      art.releasePointerCapture(e.pointerId)
      send('drag')
    })
    art.addEventListener('pointerup', e => {
      if (!armed) { clearTimeout(hold); return }
      // Run exactly what is lit.
      aimAt(e.clientX - press[0], e.clientY - press[1])
      const i = picked
      disarm(i)
      // A gesture is not a click: keep double and triple click counting clean.
      press = null
      if (i >= 0) act(i)
    })
    art.addEventListener('pointercancel', () => { press = null; disarm() })
    art.addEventListener('click', e => {
      if (!press) return
      press = null
      // Keep the target still until a possible third click has landed.
      if (e.detail === 2) pendingDouble = setTimeout(() => changeView(false), 350)
      if (e.detail === 3) changeView(true)
    })
    // Scroll over the tile for Spotify's volume, 5% a notch.
    art.addEventListener('wheel', e => {
      if (!tileMode()) return
      e.preventDefault()
      const n = Math.max(0, Math.min(100, level.valueAsNumber + (e.deltaY < 0 ? 5 : -5)))
      setLevel(n)
      notify('Volume ' + n + '%')
    }, {passive: false})
  }
  window.liked = text => notify(text)
  // Keys on the tile: B library, Space play/pause, Left/Right previous/next, L like.
  document.addEventListener('keydown', e => {
    if (!tileMode() || e.ctrlKey || e.altKey || e.metaKey) return
    if (e.key.toLowerCase() === 'b') {
      e.preventDefault()
      changeView(false)
      save.click()
      return
    }
    const id = {' ': 'play', ArrowRight: 'next', ArrowLeft: 'prev', l: 'like', L: 'like'}[e.key]
    const i = dialActions.findIndex(a => a.id === id)
    if (i < 0) return
    e.preventDefault()
    act(i)
  })
  // The pane can be wanted even when Spotify supplies every line and
  // the person has never granted permission to contact LRCLIB.
  let current = null, requested = false, active = false, automatic = false
  let lyricsWanted = false, beforeSettings = null
  function temporarily(fn) {
    const prior = automatic
    automatic = true
    try { fn() } finally { automatic = prior }
  }
  let spotifyState = 'idle'
  let anchor = null, timer
  function stopClock() { clearInterval(timer); anchor = null }
  function updateClock() {
    clearInterval(timer)
    paintPager()
    if (!artworkOnly && !lyrics.hidden && anchor?.playing && appearance.hidden) {
      timer = setInterval(() => {
        const positionMs = Math.min(current.durationMs, Math.round(anchor.positionMs + performance.now() - anchor.at))
        receive({type:'timeline_tick',payload:{trackId:current.trackId,playing:true,positionMs}})
        paintPager()
      }, 100)
    }
  }

  // Timing benchmark. For one song, logs when each karaoke word starts and finishes
  // lighting up, next to Spotify's vocal and bass loudness every 10 ms (core measures
  // it from Spotify's audio only while this runs; no sound is kept). Saved as one
  // JSON file in %APPDATA%\Waves to compare the fill with where the voice really is.
  let bench = null, pendingSave = null
  // SMTC may correct duration on Play, which changes the host's track ID.
  // Keep capture alive across that correction, without changing player identity.
  function continueBench(p) {
    const t = bench.track
    if (!['title','artist','album'].every(k => t[k] === p[k]) ||
        Math.abs(t.durationMs - p.durationMs) > 1500) return false
    if (bench.corrections.length < 32) bench.corrections.push({
      at:Math.round(songNow()), from:t.durationMs, to:p.durationMs
    })
    // The next track update clears displayed before the repeat tick arrives.
    // Keep the previous rows by reference until the new set is populated.
    if (displayed.length) bench.lastLines = displayed
    if (bench.frames.length && bench.frames.at(-1)[0] >= t.durationMs - 2000)
      bench.beforeReset = {lines:displayed.length ? displayed : bench.lastLines, durationMs:t.durationMs}
    t.durationMs = p.durationMs
    return true
  }
  const songNow = () => anchor ? anchor.positionMs + (anchor.playing ? performance.now() - anchor.at : 0) : 0
  function benchLabel(text) { benchButton.textContent = text }
  function startBench() {
    if (!current) return notify('Play a song first')
    if (pendingSave) return notify('Waiting for benchmark save')
    bench = {version: 2, corrections: [], batches: 0, schedules: [], revisions: [], frameFields: ['ms','voiceDb','bassDb','fluxDb','bandsDb'], track: {title: current.title, artist: current.artist, album: current.album,
      durationMs: current.durationMs}, startedAtMs: Math.round(songNow()), frames: [], words: {}, mode: '', taps: []}
    recordRevision(displayed)
    if (activeSchedule) bench.schedules.push(activeSchedule)
    if (!appearance.hidden) settings.click()
    benchObserver.observe(lyrics, {subtree: true, attributes: true, attributeFilter: ['style']})
    send('bench:on')
    benchLabel('Recording song audio · press here to stop and save')
    benchButton.setAttribute('aria-pressed', 'true')
    notify('Recording the song for the timing check · taps optional')
  }
  function stopBench(reason = 'manual', position = songNow()) {
    if (!bench) return
    const data = bench
    bench = null
    benchObserver.disconnect()
    send('bench:off')
    benchButton.removeAttribute('aria-pressed')
    data.stopReason = reason
    data.stoppedAtMs = Math.round(position)
    const prior = reason === 'repeat' && data.beforeReset
    const source = prior?.lines || (displayed.length ? displayed : data.lastLines) || []
    if (prior) data.track.durationMs = prior.durationMs
    delete data.beforeReset
    delete data.lastLines
    data.lines = source.map(line => ({startMs: line.startMs, endMs: line.endMs, text: line.text,
      partsEstimated: line.partsEstimated,
      parts: Array.isArray(line.parts) ? line.parts.map(p => ({startMs: p.startMs, text: p.text})) : undefined}))
    try {
      data.plan = WavesTiming.learn(data)
      if (data.plan) remember(data.plan)
    } catch { data.analysisFailed = true }
    data.words = Object.entries(data.words).map(([key, w]) => ({line: +key.split(':')[0], word: +key.split(':')[1], ...w}))
    pendingSave = {count:data.frames.length, reason}
    benchLabel('Saving benchmark…')
    send('bench:save:' + JSON.stringify(data))
  }
  window.benchSaved = path => {
    const {count,reason} = pendingSave || {}
    pendingSave = null
    const status = !path ? 'Benchmark save failed' : count
      ? 'Saved ' + count + ' frames' : 'No frames · diagnostic saved'
    benchLabel(status + ' · ' + reason)
    benchButton.title = path || status
    notify(status + ' · ' + reason)
  }
  window.benchFrames = ({frames, ago, taps = [], first = 0}) => {
    if (!bench) return
    if (ago < 0) return stopBench('capture-error')
    bench.batches++
    if (!anchor?.playing) return
    // Key taps are read by core in any app, so they count even when Waves isn't focused.
    for (const tapAgo of taps) mark(songNow() - Math.max(0, tapAgo))
    const end = songNow() - Math.max(0, ago)
    // Ties the saved WAV to song time: frame `first` (10 ms each, 160 samples at 16 kHz)
    // is the first frame of this batch.
    if (frames.length) (bench.audioSync ??= []).push([first, Math.round(end - (frames.length - 1) * 10)])
    frames.forEach((frame, i) => bench.frames.push([Math.round(end - (frames.length - 1 - i) * 10), ...frame]))
  }
  // When each word span's fill starts (above 0) and completes (100%).
  const benchObserver = new MutationObserver(records => {
    if (!bench) return
    const t = Math.round(songNow())
    for (const record of records) {
      const span = record.target
      const row = span.parentElement
      if (span.tagName !== 'SPAN' || !row?.matches('p')) continue
      const fill = parseFloat(span.style.getPropertyValue('--fill'))
      const key = Array.prototype.indexOf.call(lyrics.children,row) + ':' + Array.prototype.indexOf.call(row.children,span)
      if (key.startsWith('-1:') || key.endsWith(':-1')) continue
      const w = bench.words[key] ??= {text: span.textContent}
      if (fill > 0 && w.litMs === undefined) w.litMs = t
      if (fill >= 100 && w.fullMs === undefined) w.fullMs = t
      bench.mode = get('#lyric-style small')?.textContent || bench.mode
    }
  })
  benchButton.onclick = () => bench ? stopBench() : startBench()
  // Tap along: while a benchmark records, tap any key (in any app; core reads the
  // keys) or click the lyrics the moment each word starts in your ears. The taps
  // are the reference the highlight is measured against.
  function mark(songMs) {
    if (!bench) return
    const row = lyrics.querySelector('p[aria-current]')
    bench.taps.push([Math.round(songMs), row ? Array.prototype.indexOf.call(lyrics.children,row) : -1])
    benchLabel(`Recording · ${bench.taps.length} taps · press here to stop and save`)
    lyrics.classList.remove('tapped')
    void lyrics.offsetWidth
    lyrics.classList.add('tapped')
  }
  // Keys pressed while Waves has focus are swallowed so they don't also act on the
  // player; core already counted them.
  document.addEventListener('keydown', e => {
    if (!bench || e.ctrlKey || e.altKey || e.metaKey || e.key === 'Tab' || e.key === 'Escape') return
    e.preventDefault(); e.stopImmediatePropagation()
  }, true)
  lyrics.addEventListener('pointerdown', e => {
    if (e.button === 0 && bench && !panel.hidden) mark(songNow() - Math.max(0, performance.now() - e.timeStamp))
  })

  // Search runs inside the Spotify Desktop app the person is signed in to. Waves only
  // shows its results and presses Spotify's own Play buttons. No Web API login.
  function libraryButton() {
    save.title = save.ariaLabel = library.hidden ? 'Search, Liked Songs and playlists' : 'Back to player (Esc)'
    save.querySelector('svg').innerHTML = library.hidden
      ? '<circle cx="10" cy="10" r="7"/><path d="m15 15 6 6"/>'
      : '<path d="M20 12H4m7-7-7 7 7 7"/>'
  }
  libraryButton()
  library.addEventListener('focusin', e => { lastFocus = e.target })
  library.removeAttribute('aria-labelledby')
  library.ariaLabel = 'Spotify library'
  library.onsubmit = e => e.preventDefault()
  library.innerHTML = '<div id="spotifySearch"><input type="search" aria-label="Search" placeholder="Search Spotify" maxlength="120" autocomplete="off" spellcheck="false">' +
    '<button type="button" id="openSearch" title="Open this search in Spotify">Open</button></div>' +
    '<div id="shortcuts" role="group" aria-label="Library views"><button type="button" id="browse">Browse</button><button type="button" id="liked">Liked Songs</button><button type="button" id="lists">Playlists</button></div>' +
    '<div id="results" role="group" aria-label="Spotify results" aria-live="polite"></div>'
  const query = get('#spotifySearch input'), results = get('#results')
  const kinds = {track:'Song', artist:'Artist', album:'Album', playlist:'Playlist', show:'Podcast',
    episode:'Episode', audiobook:'Audiobook', user:'Profile'}
  // Playlists and albums open their songs right here, and artists their page (Popular,
  // Discography...), like Spotify opens them.
  const opens = item => item.kind === 'playlist' || item.kind === 'album' || item.kind === 'artist'
  let pending, shown = null, filter = 'all'
  const term = () => query.value.trim()
  function status(text) {
    const p = document.createElement('p')
    p.className = 'searchStatus'
    p.textContent = text
    results.replaceChildren(p)
  }
  function ask() {
    clearTimeout(pending)
    leaveShelf()
    shown = null
    filter = 'all'
    status(term() ? 'Searching Spotify…' : 'Loading recent searches…')
    send('find:' + term())
  }
  query.oninput = () => { clearTimeout(pending); pending = setTimeout(ask, 250) }
  // Clicking back into the search box while a library view is open returns to the search,
  // even when the text is unchanged (retyping the same term fires no input).
  query.addEventListener('click', () => { if (shelf && term()) ask() })
  query.onkeydown = e => {
    if (e.key !== 'Enter') return
    e.preventDefault()
    // From Browse, Playlists or an opened list, Enter starts a fresh search for the box's text.
    if (shelf && term()) return ask()
    const first = results.querySelector('.result')
    if (first && shown === term()) first.click()
    else if (term()) send('spotify:search:' + term())
  }
  // Spotify takes focus for a moment on each search. Put the caret back where it was.
  let caret = null
  query.addEventListener('blur', () => { caret = [query.selectionStart, query.selectionEnd] })
  window.refocusSearch = () => {
    if (library.hidden || shelf || document.activeElement === query) return
    query.focus()
    if (caret) query.setSelectionRange(...caret)
  }
  get('#openSearch').onclick = () => send(term() ? 'spotify:search:' + term() : 'spotify:home')
  // Spotify's filters (All, Songs, Playlists...) as a row of chips above the results.
  function filterRow(list, on) {
    const row = document.createElement('div')
    row.className = 'searchFilters'
    row.setAttribute('role', 'group')
    row.ariaLabel = 'Filter results'
    for (const f of list) {
      const b = document.createElement('button')
      b.type = 'button'
      b.textContent = f.name
      b.setAttribute('aria-pressed', String(f.id === on))
      b.onclick = () => {
        if (f.id === filter) return
        filter = f.id
        for (const other of row.children) other.setAttribute('aria-pressed', String(other === b))
        const p = document.createElement('p')
        p.className = 'searchStatus'
        p.textContent = 'Loading ' + f.name + '…'
        results.replaceChildren(row, p)
        send('filter:' + f.id)
      }
      row.append(b)
    }
    scrollable(row)
    return row
  }
  // A row of chips wider than the panel scrolls sideways: by mouse wheel, by dragging it,
  // and with a fade on whichever side has more. The pressed chip is brought into view.
  function scrollable(row) {
    const ends = () => {
      row.classList.toggle('moreLeft', row.scrollLeft > 2)
      row.classList.toggle('moreRight', row.scrollLeft + row.clientWidth < row.scrollWidth - 2)
    }
    row.addEventListener('scroll', ends, {passive:true})
    new ResizeObserver(() => {
      ends()
      const on = row.querySelector('[aria-pressed=true]')
      if (on && (on.offsetLeft < row.scrollLeft || on.offsetLeft + on.offsetWidth > row.scrollLeft + row.clientWidth))
        row.scrollLeft = on.offsetLeft - 8
    }).observe(row)
    row.addEventListener('wheel', e => {
      if (row.scrollWidth <= row.clientWidth) return
      const step = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY
      const room = step > 0 ? row.scrollWidth - row.clientWidth - row.scrollLeft : row.scrollLeft
      // At either end the wheel goes back to scrolling the results.
      if (room <= 0) return
      e.preventDefault()
      row.scrollLeft += step
    }, {passive:false})
    let from = null, moved = false
    row.addEventListener('pointerdown', e => {
      if (e.button !== 0 || row.scrollWidth <= row.clientWidth) return
      from = {x:e.clientX, left:row.scrollLeft, id:e.pointerId}
      moved = false
    })
    row.addEventListener('pointermove', e => {
      if (!from || e.pointerId !== from.id) return
      const dx = e.clientX - from.x
      if (!moved && Math.abs(dx) < 5) return
      if (!moved) { moved = true; row.setPointerCapture(e.pointerId); row.classList.add('dragging') }
      row.scrollLeft = from.left - dx
    })
    const end = () => { from = null; row.classList.remove('dragging') }
    row.addEventListener('pointerup', end)
    row.addEventListener('pointercancel', end)
    // A drag isn't a press: don't switch filters when it ends over a chip.
    row.addEventListener('click', e => { if (moved) { e.stopPropagation(); e.preventDefault(); moved = false } }, true)
  }
  const sectionOf = item => item.section || kinds[item.kind] + 's'
  // Results keep Spotify's own sections and order: Top result, Songs, Artists, Playlists,
  // "Featuring …" and the rest, each under the heading Spotify gives it.
  window.searchResults = r => {
    if ((library.hidden && !resumeLibrary) || shelf || r.term !== term()) return
    shown = r.term
    if (r.filter) filter = r.filter
    const chips = r.filters?.length ? [filterRow(r.filters, filter)] : []
    if (r.error || !r.items.length) {
      status(r.error || (r.recent ? 'No recent searches yet.' : 'No results in Spotify.'))
      results.prepend(...chips)
      return
    }
    const parts = [...chips]
    const order = r.recent ? ['Recent searches'] : [...new Set(r.items.map(sectionOf))]
    for (const label of order) {
      const h = document.createElement('strong')
      h.textContent = label
      parts.push(h)
      for (const item of r.recent ? r.items : r.items.filter(item => sectionOf(item) === label)) {
        const b = document.createElement('button')
        b.type = 'button'
        b.className = 'result'
        const name = document.createElement('span')
        name.textContent = item.name
        const sub = document.createElement('small')
        // Like Spotify's cards: the kind, then who made it.
        sub.textContent = item.kind === 'track' ? item.sub || kinds.track
          : [kinds[item.kind], item.sub].filter(Boolean).join(' • ')
        b.append(name, sub)
        if (!r.recent && opens(item)) {
          b.classList.add('opens')
          b.title = 'Open ' + item.name
          b.onclick = () => openList(item, 'search')
        } else {
          b.title = 'Play ' + item.name
          b.onclick = () => { send('play:' + item.i + ':' + item.id); notify('Requested ' + item.name) }
        }
        parts.push(b)
      }
    }
    results.replaceChildren(...parts)
  }
  // Browse, Liked Songs and Playlists show as lists right here, read from Spotify Desktop
  // (see shelf.rs). Four rows fit at a time; scrolling near the end asks Spotify for more.
  const tabs = {browse:get('#browse'), liked:get('#liked'), lists:get('#lists')}
  const titles = {browse:'Browse', liked:'Liked Songs', lists:'Playlists'}
  let shelf = null
  // Each view looks the way Spotify shows it: Browse and a category's cards are tiles,
  // Liked Songs and Playlists are lists (like Spotify's track list and Your Library).
  const paintLook = () => { results.dataset.look = shelf && /^(browse|genre)$/.test(shelf.view) ? 'grid' : 'list' }
  // A playlist or album's songs, opened from Playlists, a Browse category or search.
  // Back returns to where it was opened, the way Spotify's own Back does.
  function openList(item, from) {
    clearTimeout(pending)
    const parent = from === 'search' ? {view:'search'} : {view:shelf.view, title:shelf.title}
    for (const [name,button] of Object.entries(tabs)) button.setAttribute('aria-pressed',
      String(name === (parent.view === 'genre' ? 'browse' : parent.view)))
    // 'open' until Spotify says what it opened: a song list or an artist's page.
    shelf = {view:'open', done:true, loading:true, count:0, title:item.name, parent}
    results.dataset.shelf = 'open'
    paintLook()
    results.scrollTop = 0
    status('Loading ' + item.name + '…')
    send('shelf:' + (from === 'search' ? 'found:' : 'open:') + item.i + ':' + item.id)
  }
  function goBack() {
    const parent = shelf?.parent
    if (!parent || parent.view === 'search') return ask()
    shelf = {view:parent.view, done:true, loading:true, count:0, title:parent.title}
    results.dataset.shelf = parent.view
    paintLook()
    status('Loading ' + (parent.title || titles[parent.view]) + '…')
    send('shelf:back')
  }
  function backButton() {
    const back = document.createElement('button')
    back.type = 'button'
    back.className = 'result shelfBack'
    const to = shelf.parent?.view === 'search' ? 'Search' : shelf.parent?.title || titles[shelf.parent?.view] || 'Back'
    back.textContent = '‹ ' + to
    back.title = 'Back to ' + to
    back.onclick = goBack
    return back
  }
  function leaveShelf() {
    shelf = null
    delete results.dataset.shelf
    for (const tab of Object.values(tabs)) tab.setAttribute('aria-pressed','false')
  }
  function openShelf(view, genre) {
    clearTimeout(pending)
    shown = null
    const tab = view === 'genre' ? 'browse' : view
    for (const [name,button] of Object.entries(tabs)) button.setAttribute('aria-pressed',String(name === tab))
    shelf = {view, done:false, loading:true, count:0, title:view === 'genre' ? genre.name : titles[view]}
    results.dataset.shelf = view
    paintLook()
    results.scrollTop = 0
    status('Loading ' + (view === 'genre' ? genre.name : titles[view]) + '…')
    send('shelf:' + (view === 'genre' ? 'genre:' + genre.id : view))
  }
  for (const [view,button] of Object.entries(tabs)) {
    button.setAttribute('aria-pressed','false')
    button.onclick = () => {
      // A failed load retries in place. A second press on a loaded list returns to search.
      if (shelf?.failed && shelf.view === view) return openShelf(view)
      if (shelf && (shelf.view === view || view === 'browse' && shelf.view === 'genre')) return ask()
      openShelf(view)
    }
  }
  function shelfRow(item) {
    const b = document.createElement('button')
    b.type = 'button'
    b.className = 'result'
    const name = document.createElement('span')
    name.textContent = item.name
    b.append(name)
    if (item.sub) {
      const sub = document.createElement('small')
      sub.textContent = item.sub
      b.append(sub)
    }
    if (item.kind === 'genre') {
      b.title = 'Show ' + item.name
      b.onclick = () => openShelf('genre', item)
    } else if (opens(item) && /^(lists|genre|artist)$/.test(shelf.view)) {
      b.classList.add('opens')
      b.title = 'Open ' + item.name
      b.onclick = () => openList(item, 'shelf')
    } else {
      b.title = 'Play ' + item.name
      b.onclick = () => { send('pick:' + item.i + ':' + item.id); notify('Requested ' + item.name) }
    }
    return b
  }
  function loadMore() {
    if (!shelf || shelf.done || shelf.loading) return
    shelf.loading = true
    const p = document.createElement('p')
    p.className = 'searchStatus shelfMore'
    p.textContent = 'Loading more…'
    results.append(p)
    send('shelf:more')
  }
  // Ask for more before the last row comes into view, so scrolling never hits a wall.
  function nearEnd() {
    return results.scrollTop + results.clientHeight >= results.scrollHeight - 96
  }
  // A taller viewport can reveal the end without generating a scroll event.
  new ResizeObserver(() => {
    if (!library.hidden && shelf && results.clientHeight && nearEnd()) loadMore()
  }).observe(results)
  results.addEventListener('scroll', () => { if (shelf && nearEnd()) loadMore() }, {passive:true})
  window.shelfItems = r => {
    if ((library.hidden && !resumeLibrary) || !shelf) return
    if (shelf.view === 'open' && /^(tracks|artist)$/.test(r.view)) {
      shelf.view = results.dataset.shelf = r.view
      shelf.done = false
    }
    if (r.view !== shelf.view) return
    shelf.loading = false
    results.querySelector('.shelfMore')?.remove()
    if (r.error) {
      if (!shelf.count) {
        shelf.done = shelf.failed = true
        status(r.error)
        if (shelf.parent) results.prepend(backButton())
        if (shelf.view === 'liked' || shelf.view === 'lists') {
          const view = shelf.view
          const retry = document.createElement('button')
          retry.type = 'button'
          retry.textContent = 'Retry ' + titles[view]
          retry.onclick = () => openShelf(view)
          results.append(retry)
        }
        return
      }
      shelf.done = true
      return
    }
    // An artist's page keeps Spotify's headings: Popular, Discography, Fans also like...
    const rows = []
    for (const item of r.items) {
      if (shelf.view === 'artist' && item.section && item.section !== shelf.section) {
        const h = document.createElement('strong')
        h.textContent = shelf.section = item.section
        rows.push(h)
      }
      rows.push(shelfRow(item))
    }
    if (!r.from) {
      const parts = []
      if (shelf.view === 'tracks' || shelf.view === 'artist') {
        parts.push(backButton())
        const play = document.createElement('button')
        play.type = 'button'
        play.className = 'result shelfBack shelfPlay'
        play.textContent = '▶ Play ' + shelf.title
        play.title = 'Play ' + shelf.title + ' in Spotify'
        play.onclick = () => { send('pick:0:*'); notify('Requested ' + shelf.title) }
        parts.push(play)
      } else if (shelf.view === 'genre') {
        const back = document.createElement('button')
        back.type = 'button'
        back.className = 'result shelfBack'
        back.textContent = '‹ Browse'
        back.title = 'Back to Browse'
        back.onclick = () => openShelf('browse')
        parts.push(back)
      }
      results.replaceChildren(...parts, ...rows)
      if (!rows.length) status('Nothing here yet.')
    } else {
      results.append(...rows)
    }
    shelf.count += r.items.length
    shelf.done = r.done || (!!r.from && !rows.length)
    // Keep going while the list is still too short to scroll.
    if (!library.hidden && nearEnd()) loadMore()
  }
  function closeExtras(except) {
    temporarily(() => {
      for (const [button,box] of [[save,library],[speaker,sound],[expand,lyrics]]) {
        if (button !== except && !box.hidden) button.click()
      }
    })
  }
  // Bring lyrics back once nothing else needs their space.
  function restoreLyrics() {
    if (!lyricsWanted || !current || !lyrics.hidden || !appearance.hidden || panel.hidden ||
        !library.hidden || !sound.hidden) return
    temporarily(() => expand.click())
  }
  // Interruptions keep the live list and any in-flight response. A deliberate
  // close starts fresh next time, so Spotify can refresh its library.
  let resumeLibrary = false, returnFromVolume = false, lastFocus, scroll = 0
  // Settings hides the list with CSS before its mutation observer fires.
  settings.addEventListener('click', () => {
    if (appearance.hidden && !library.hidden) scroll = results.scrollTop
  }, true)
  save.onclick = () => {
    if (library.hidden) closeExtras(save)
    if (!library.hidden && appearance.hidden) scroll = results.scrollTop
    library.hidden = !library.hidden
    libraryButton()
    save.setAttribute('aria-expanded',String(!library.hidden))
    if (!library.hidden) {
      returnFromVolume = false
      if (root.dataset.layout === 'banner') measure()
      if (resumeLibrary) {
        resumeLibrary = false
        results.scrollTop = scroll
        const target = library.contains(lastFocus) ? lastFocus : get('#shortcuts [aria-pressed=true]') || query
        target.focus({preventScroll:true})
        if (shelf && nearEnd()) loadMore()
      } else {
        query.focus()
        query.select()
        ask()
      }
    } else {
      resumeLibrary = automatic && !!current && (!appearance.hidden || returnFromVolume)
      if (!resumeLibrary) clearTimeout(pending)
      if (!automatic) restoreLyrics()
    }
  }
  // Settings can interrupt an already open volume or search panel.
  // Returning through Done or Escape restores that panel before lyrics.
  function onAppearance() {
    if (!appearance.hidden) {
      if (!beforeSettings) beforeSettings = !sound.hidden ? speaker : !library.hidden ? save : null
      closeExtras()
    } else {
      const prior = beforeSettings
      beforeSettings = null
      if (prior && current && !panel.hidden) prior.click()
      else restoreLyrics()
    }
  }
  new MutationObserver(onAppearance)
    .observe(appearance, {attributes:true, attributeFilter:['hidden']})
  // A banner temporarily unfolds for rich panels. Re-measure even when
  // banner CSS initially hides the requested panel and its size is unchanged.
  const panelObserver = new MutationObserver(measure)
  for (const box of [library, lyrics, appearance, sound]) {
    panelObserver.observe(box, {attributes:true, attributeFilter:['hidden']})
  }
  // Spotify Desktop owns the volume. Read it when the panel opens and while it stays open,
  // so changes made in Spotify show up here too.
  let poll, lastLevel = 50
  speaker.onclick = () => {
    if (sound.hidden) {
      if (!library.hidden) returnFromVolume = true
      closeExtras(speaker)
    }
    sound.hidden = !sound.hidden
    speaker.setAttribute('aria-expanded',String(!sound.hidden))
    clearInterval(poll)
    if (!sound.hidden) {
      sentLevel = undefined
      level.focus()
      send('volume?')
      poll = setInterval(() => { if (!level.matches(':active')) send('volume?') }, 1500)
    } else if (!automatic) {
      if (returnFromVolume && resumeLibrary) save.click()
      else restoreLyrics()
    }
  }
  document.addEventListener('keydown', e => {
    if (e.defaultPrevented || e.isComposing || panel.hidden) return
    const back = e.altKey && e.key === 'ArrowLeft' && !e.ctrlKey && !e.shiftKey && !e.metaKey
    if (!back && (e.key !== 'Escape' || !appearance.hidden || appearance.contains(e.target))) return
    if (!appearance.hidden) { e.preventDefault(); settings.click(); return }
    if (sound.hidden && library.hidden && lyrics.hidden) return
    e.preventDefault()
    if (!sound.hidden) speaker.click()
    else if (!library.hidden) { save.click(); save.focus({preventScroll:true}) }
    else if (!lyrics.hidden) expand.click()
  })
  level.ariaLabel = 'Spotify volume'
  const mute = get('#mute')
  let tween
  function paintVolume(n) {
    cancelAnimationFrame(tween)
    level.value = n
    level.nextElementSibling.value = n + '%'
    level.style.setProperty('--progress', n + '%')
    const label = n ? 'Mute' : 'Unmute'
    // Fade the label instead of snapping between words.
    if (mute.textContent !== label) {
      mute.animate([{opacity:0.15},{opacity:1}], {duration:180, easing:'ease-out'})
      mute.textContent = label
    }
    get('#waves').setAttribute('d', !n ? 'M16 10l5 5m0-5-5 5' : 'M16 8q4 4 0 8M19 5q7 7 0 14')
  }
  // Glide the slider to a new level for mute and unmute.
  function glideVolume(to) {
    const from = level.valueAsNumber, start = performance.now()
    paintVolume(to)
    const step = now => {
      const t = Math.min(1, (now - start) / 180), eased = 1 - (1 - t) ** 3
      const n = Math.round(from + (to - from) * eased)
      level.value = n
      level.nextElementSibling.value = n + '%'
      level.style.setProperty('--progress', n + '%')
      if (t < 1) tween = requestAnimationFrame(step)
    }
    tween = requestAnimationFrame(step)
  }
  // Send every step while dragging so Spotify follows the thumb, not just the release.
  // The core keeps only the newest level, so a fast drag never queues up stale steps.
  // A read already on its way from Spotify can be older than the level just picked here.
  // Ignore reads for a moment after a local change so the button doesn't flicker back.
  let sentLevel, heldUntil = 0
  function setLevel(n, glide) {
    if (n) lastLevel = n
    heldUntil = performance.now() + 1200
    glide ? glideVolume(n) : paintVolume(n)
    if (n !== sentLevel) send('volume:' + (sentLevel = n))
  }
  level.oninput = () => setLevel(level.valueAsNumber)
  level.onchange = () => setLevel(level.valueAsNumber)
  // Spotify's slider has no separate mute, so mute means 0 and unmute restores the last level.
  mute.onclick = () => setLevel(level.valueAsNumber ? 0 : lastLevel, true)
  window.setSpotifyVolume = n => {
    if (n == null) {
      speaker.title = 'Spotify volume not found. Open Spotify Desktop and try again.'
      if (!sound.hidden) { notify('Spotify volume not found'); speaker.onclick() }
      return
    }
    if (level.matches(':active') || performance.now() < heldUntil) return
    speaker.title = 'Spotify volume ' + n + '%'
    if (n) lastLevel = n
    paintVolume(n)
  }
  shuffle.onclick = () => send('shuffle')
  repeat.onclick = () => send('repeat')
  window.setControls = state => {
    shuffle.disabled = state.shuffle == null
    repeat.disabled = state.repeat == null
    shuffle.title = shuffle.disabled ? 'Spotify has not enabled shuffle' : 'Shuffle'
    repeat.title = repeat.disabled ? 'Spotify has not enabled repeat' : ['Repeat off','Repeat one','Repeat all'][state.repeat]
    shuffle.setAttribute('aria-pressed',String(!!state.shuffle))
    repeat.setAttribute('aria-pressed',String(!!state.repeat))
    repeat.classList.toggle('one',state.repeat === 1)
    if (state.volume) window.setSpotifyVolume(state.volume[1] ? 0 : state.volume[0])
  }
  window.setControls({})
  speaker.title = 'Spotify volume'

  function loadLines() {
    if (requested || !current || lyrics.hidden) return
    // Wait for Spotify's own lyrics first. LRCLIB is only the fallback.
    if (spotifyState !== 'off') {
      if (spotifyState !== 'on') lyrics.replaceChildren()
      return
    }
    if (!active && allowed) { active = true; send('lyrics:on') }
    if (!active) {
      const permit = document.createElement('button')
      permit.id = 'fetchLyrics'
      permit.textContent = 'Load synced lyrics'
      permit.onclick = () => { allowLrclib(true); active = true; send('lyrics:on'); loadLines() }
      lyrics.replaceChildren('While lyrics are open, send song title, artist, album and duration to LRCLIB.',permit)
      return
    }
    requested = true
    lyrics.textContent = 'Looking for synced lyrics…'
    send('lyrics')
  }
  window.lyricError = text => { requested = false; lyrics.textContent = text }

  // Reuse the adaptive theme with local album pixels only. No desktop capture.
  const sample = document.createElement('canvas')
  sample.id = 'scenery'
  sample.width = sample.height = 1
  sample.setAttribute('aria-hidden','true')
  document.body.append(sample)
  function sampleCover() {
    if (!cover.complete || !cover.naturalWidth || cover.hidden) return [35,55,74]
    const ctx = sample.getContext('2d', {willReadFrequently:true})
    ctx.drawImage(cover,0,0,1,1)
    return Array.from(ctx.getImageData(0,0,1,1).data.slice(0,3))
  }
  const receive = makePlayer(command => {
    if (!panel.hidden) send(JSON.stringify(command))
  }, sampleCover)
  // Click a lyric line to jump the song to it. Only lines with a real start:
  // lines Spotify hasn't reached yet can sit at the song's end.
  lyrics.addEventListener('click', e => {
    const row = e.target.closest?.('#lyrics > p')
    // While a benchmark records, clicks are taps, not seeks.
    if (bench || !row || panel.hidden || getSelection()?.toString()) return
    const line = displayed[Array.prototype.indexOf.call(lyrics.children,row)]
    if (!Number.isFinite(line?.startMs) || !current || line.startMs >= current.durationMs - 1000) return
    send(JSON.stringify({type:'player_seek',payload:{positionMs:Math.max(0, Math.round(line.startMs))}}))
  })
  get('#themes [value=game]').textContent = 'Adaptive art'
  get('#themes [value=game]').title = 'Tint the transparent background from the current cover'
  get('#scene-row').hidden = true
  cover.addEventListener('load', () => queueMicrotask(() => get('#scene').onchange()))
  cover.addEventListener('error', () => get('#scene').onchange())
  expand.addEventListener('click', () => {
    if (!automatic) {
      if (lyrics.hidden) send('reset-lyric-height')
      lyricsWanted = !lyrics.hidden
      send(lyricsWanted ? 'pane:on' : 'pane:off')
      if (!lyricsWanted) { active = false; send('lyrics:off') }
    }
    if (!lyrics.hidden) {
      returnFromVolume = resumeLibrary = false
      closeExtras(expand)
      loadLines()
    }
    updateClock()
  })
  // Called by the host after the page is rebuilt (hide and restore, reconnect).
  window.resumeLyrics = consent => {
    active = consent === true
    lyricsWanted = true
    restoreLyrics()
  }
  // makePlayer retains the supplied array. Spotify reissues the same text with
  // revised times at every highlight. Reuse the rows so the player's normal
  // timeline path can smoothly center the next line without resetting scroll.
  let displayed = [], replay = null, activeSchedule = null
  let plans = []
  function remember(plan) {
    plans = [plan,...plans.filter(p => p.key !== plan.key)].slice(0,12)
  }
  window.restoreTiming = entries => { if (Array.isArray(entries)) plans = entries.filter(p => typeof p?.key === 'string' && Array.isArray(p.starts) && Array.isArray(p.rows)) }
  function recordRevision(lines) {
    if (!bench) return
    const starts = lines.map(l => l.startMs)
    const previous = bench.revisions.at(-1)?.starts
    if (previous?.length === starts.length && previous.every((v,i) => v === starts[i])) return
    bench.revisions.push({at:Math.round(songNow()), starts})
  }

  // The embedded player calls estimateCues after marking its current row.
  // Keep its native estimator as the fallback for unknown rows and previews.
  const estimateDefault = window.estimateCues
  window.estimateCues = (words, span, pace) => {
    const original = estimateDefault(words,span,pace)
    const row = lyrics.querySelector('p[aria-current="true"]')
    const i = row ? Array.prototype.indexOf.call(lyrics.children,row) : -1
    const line = displayed[i]
    if (!line || !current) return original
    const p = WavesTiming.plan(displayed,i,current.durationMs,replay?.rows[i])
    const use = p && WavesTiming.valid(p.cues,words.length,span)
    if (!use) return original
    // The karaoke preview has separate starts and ends (including rests).
    // Preserve its phrasing on the first pass, compressing open lines only.
    const split = !Array.isArray(original)
    let offsets = p.cues, ends = offsets.slice(1)
    if (split && (p.source === 'pace' || p.source === 'estimated') &&
        Array.isArray(original?.starts) && Array.isArray(original.ends) &&
        original.starts.length === words.length && original.ends.length === words.length &&
        original.starts.every((t,j) => Number.isFinite(t) && t >= 0 &&
          Number.isFinite(original.ends[j]) && original.ends[j] > t && (!j || t >= original.ends[j-1]))) {
      const scale = Math.min(1, offsets.at(-1) / Math.max(1,original.ends.at(-1)))
      const rescale = t => Math.round(t*scale)
      ends = original.ends.map(rescale)
      offsets = [...original.starts.map(rescale),ends.at(-1)]
    }
    // When the line only became current a moment after its start (its time arrived
    // late), don't light every overdue word in one frame: start the first word now and
    // squeeze the rest so the line still ends on time. Real word timing is left alone,
    // and so is a seek far into a line.
    const late = Math.round(songNow() - line.startMs), last = offsets.at(-1)
    if (p.source !== 'provided' && late > 150 && late < Math.min(800, last*0.5)) {
      const squeeze = t => Math.round(late + t*(last-late)/last)
      offsets = offsets.map(squeeze)
      ends = ends.map(squeeze)
    }
    if (p.source !== 'provided') {
      offsets = WavesTiming.fit(offsets,words.length,p.cues.at(-1)) ?? p.cues
      ends = split ? offsets.slice(1).map((next,j) =>
        Number.isSafeInteger(ends[j]) ? Math.max(offsets[j]+1,Math.min(next,ends[j])) : next
      ) : offsets.slice(1)
    }
    activeSchedule = {at:Math.round(songNow()), line:i, startMs:line.startMs, span,
      source:p.source, offsets, ends, late}
    if (bench) bench.schedules.push(activeSchedule)
    return split ? {starts:offsets.slice(0,-1),ends} : offsets
  }
  function showLines(event) {
    const {lines, trackId} = event.payload
    if (trackId !== current?.trackId) return
    requested = true
    if (bench && displayed.length) bench.lastLines = displayed
    recordRevision(lines)
    const timingKey = plans.length && WavesTiming.key(current,lines)
    const cached = plans.length && plans.find(p => p.key === timingKey)
    replay = cached && !lines.some(l => l.parts?.length && !l.partsEstimated) &&
      WavesTiming.usable(cached,lines,current.durationMs) ? cached : null
    if (replay) lines.forEach((l,i) => { l.startMs = replay.starts[i] })
    if (lines.length && displayed.length === lines.length &&
        lyrics.childElementCount === lines.length && lyrics.firstElementChild.matches('p') &&
        lines.every((line, i) => line.text === displayed[i].text)) {
      lines.forEach((line, i) => {
        const row = displayed[i]
        row.startMs = line.startMs
        for (const key of ['endMs', 'parts', 'partsEstimated']) {
          if (key in line) row[key] = line[key]
          else delete row[key]
        }
      })
      if (anchor && !anchor.playing) receive({type:'timeline_tick', payload:anchor})
      return
    }
    displayed = lines
    receive(event)
  }
  window.deliver = event => {
    if (!event) {
      stopBench('session-lost')
      activeSchedule = replay = null
      beforeSettings = null
      returnFromVolume = resumeLibrary = false
      clearTimeout(pending)
      clearTimeout(pendingDouble)
      artworkOnly = expanded = false
      closeExtras()
      clearInterval(poll)
      stopClock()
      current = null
      displayed = []
      panel.hidden = true
      waiting.hidden = false
      setIdle(false)
      return
    }
    if (event.type === 'track_updated') {
      panel.hidden = false
      waiting.hidden = true
    }
    const p = event.payload
    const changed = event.type === 'track_updated' && current?.trackId !== p.trackId
    if (changed && bench && !continueBench(p)) stopBench('track-change')
    if (changed) {
      panel.removeAttribute('data-paused')
      stopClock()
      current = p
      activeSchedule = replay = null
      displayed = []
      requested = false
    }
    if (event.type === 'lyrics_updated') return showLines(event)
    if (event.type === 'timeline_tick' && p.trackId !== current?.trackId) return
    receive(event)
    // Keep the pane quiet between songs while Spotify's next lines load.
    if (changed && spotifyState !== 'off' && !lyrics.hidden) lyrics.replaceChildren()
    if (changed) {
      get('#scene').onchange()
      if (lyrics.hidden) restoreLyrics()
      else loadLines()
    }
    if (changed && idle) peek()
    if (event.type === 'timeline_tick') {
      if (bench && current.durationMs > 0) {
        const prior = Math.max(anchor?.positionMs || 0, bench.frames.at(-1)?.[0] || 0)
        if (p.positionMs >= current.durationMs) stopBench('ended',p.positionMs)
        else if (prior >= current.durationMs - 2000 && prior > p.positionMs + 2000 && p.positionMs < 1500)
          stopBench('repeat',Math.min(bench.beforeReset?.durationMs ?? current.durationMs, Math.max(prior,songNow())))
        else if (bench.beforeReset && p.positionMs > 2000) delete bench.beforeReset
      }
      if (current?.durationMs > 0) {
        document.documentElement.style.setProperty('--waves-progress', Math.min(1, p.positionMs / current.durationMs).toFixed(4))
      }
      panel.toggleAttribute('data-paused', !p.playing)
      anchor = {...p,at:performance.now()}
      updateClock()
    }
    if (event.type === 'track_updated') fitTitles()
  }

  // Title, artist or album text that does not fit glides across once to show the rest,
  // rests, and glides back. It follows the window width, so text that fits stays still.
  const titleBox = get('header section')
  const motion = matchMedia('(prefers-reduced-motion: reduce)')
  const reduced = () => motion.matches || !get('#smooth').checked
  const reportMotion = () => {
    document.documentElement.toggleAttribute('data-still', reduced())
    send(reduced() ? 'motion:reduce' : 'motion:normal')
  }
  motion.addEventListener('change', reportMotion)
  get('#smooth').addEventListener('input', reportMotion)
  reportMotion()

  // Moving to the next lyric line: the browser's own smooth scroll is a quick
  // ~200 ms swipe that the eye can't follow. Glide instead, easing in and out over
  // about half a second, so the reader's eye travels with the line. A wheel or drag
  // stops the glide at once; reduced motion keeps the instant jump.
  const scrollLyrics = lyrics.scrollTo.bind(lyrics)
  let glide = 0
  const stopGlide = () => cancelAnimationFrame(glide)
  lyrics.scrollTo = (options, y) => {
    stopGlide()
    if (typeof options !== 'object' || options.behavior !== 'smooth' || reduced()) return scrollLyrics(options, y)
    const from = lyrics.scrollTop
    const to = Math.max(0, Math.min(options.top ?? from, lyrics.scrollHeight - lyrics.clientHeight))
    const distance = to - from
    if (Math.abs(distance) < 1) return
    const duration = Math.min(900, 420 + Math.abs(distance) * 2.5)
    const begun = performance.now()
    const ease = t => t < 0.5 ? 4*t*t*t : 1 - (2 - 2*t)**3 / 2
    const step = now => {
      const t = Math.min(1, (now - begun) / duration)
      lyrics.scrollTop = from + distance * ease(t)
      if (t < 1) glide = requestAnimationFrame(step)
    }
    glide = requestAnimationFrame(step)
  }
  lyrics.addEventListener('wheel', stopGlide, {passive: true})
  lyrics.addEventListener('pointerdown', stopGlide)
  // In the banner, text that does not fit runs past like a news ticker instead: a second copy
  // follows the first, so the loop never shows a gap.
  const TICKER_GAP = 40
  function fitTitles() {
    const banner = document.documentElement.dataset.layout === 'banner'
    for (const el of titleBox.children) {
      let text = el.querySelector(':scope > .scroll')
      // player.js replaces the text on a new track, which removes our span.
      const words = text ? el.dataset.text : el.textContent
      text = document.createElement('span')
      text.className = 'scroll'
      text.textContent = el.dataset.text = words
      el.replaceChildren(text)
      el.classList.remove('long', 'ticker')
      if (!el.clientWidth) continue
      const overflow = el.scrollWidth - el.clientWidth
      const long = overflow > 1
      if (long) el.title = words
      else el.removeAttribute('title')
      if (!long || reduced()) continue
      if (banner) {
        const shift = text.offsetWidth + TICKER_GAP
        const echo = document.createElement('span')
        echo.className = 'echo'
        echo.setAttribute('aria-hidden', 'true')
        echo.textContent = words
        text.append(echo)
        el.classList.add('ticker')
        el.style.setProperty('--ticker-shift', -shift + 'px')
        // About 45 px per second, slow enough to read.
        el.style.setProperty('--ticker-time', (shift / 45).toFixed(1) + 's')
        continue
      }
      el.classList.add('long')
      // Travel past the fade at the right edge so the last letters are clear.
      const shift = overflow + 18
      el.style.setProperty('--shift', -shift + 'px')
      // Each glide is 35% of a cycle at about 40 px per second; the rest are short pauses.
      el.style.setProperty('--scroll-time', Math.max(6, shift / 14).toFixed(1) + 's')
    }
  }
  new ResizeObserver(fitTitles).observe(titleBox)

  // The existing lyric rows own timing, including corrections and seeks.
  // Only the current line occupies the title slot in the slim bar.
  const pager = document.createElement('button')
  pager.type = 'button'
  pager.id = 'lyricPager'
  const ribbon = document.createElement('span')
  pager.append(ribbon)
  titleBox.after(pager)
  pager.onclick = () => viewSwitch.click()
  let pagerRow, pagerText, travel = 0, pagerIndex = -1
  function centerLine() {
    const row = lyrics.querySelector('p[aria-current]')
    if (row) lyrics.scrollTop += row.getBoundingClientRect().top - lyrics.getBoundingClientRect().top +
      (row.offsetHeight - lyrics.clientHeight) / 2
  }
  function paintPager(force = false) {
    if (!document.documentElement.hasAttribute('data-strip') || lyrics.hidden) return
    const row = lyrics.querySelector('p[aria-current]')
    const text = row ? row.textContent || '♪' : lyrics.querySelector('#fetchLyrics') ? 'Expand for lyric options' :
      lyrics.firstElementChild?.matches('p') ? current?.title || '♪' : lyrics.textContent || 'Finding lyrics…'
    if (force || row !== pagerRow || text !== pagerText) {
      pagerRow = row
      pagerText = text
      pagerIndex = row ? Array.prototype.indexOf.call(lyrics.children, row) : -1
      ribbon.textContent = text
      pager.title = text + ' · Expand lyrics'
      pager.ariaLabel = 'Expand lyrics · ' + text
      travel = Math.max(0, ribbon.scrollWidth - pager.clientWidth + 1)
      ribbon.style.transform = ''
    }
    const line = displayed[pagerIndex]
    if (!travel || !line) return
    const end = displayed[pagerIndex + 1]?.startMs ?? line.endMs ?? current.durationMs
    const fraction = Math.min(1, Math.max(0, (songNow() - line.startMs) / Math.max(1, end - line.startMs)))
    // Hold both ends briefly. Reduced motion uses discrete pages with overlap.
    const page = Math.max(1, pager.clientWidth - 30)
    const shift = reduced() ? Math.min(travel, page * Math.floor(fraction * (1 + Math.ceil(travel / page)))) :
      travel * Math.min(1, Math.max(0, (fraction - .10) / .78))
    ribbon.style.transform = 'translateX(' + (-shift).toFixed(1) + 'px)'
  }
  new ResizeObserver(() => paintPager(true)).observe(pager)
  new MutationObserver(() => paintPager()).observe(lyrics, {
    childList:true, subtree:true, attributes:true, attributeFilter:['aria-current']
  })

  // Prefer Spotify Desktop's own lyrics while the lyrics pane is open. Core reads them
  // from the signed-in Spotify app and sends them as ordinary lyric lines, so they use
  // this design. LRCLIB stays the fallback when Spotify is closed, minimized or has none.
  // spotifyState: idle (pane closed), waiting (asked Spotify), on, off (use LRCLIB).
  let spotifySent = false, fallback
  function wantSpotify() {
    const want = !lyrics.hidden && !panel.hidden && !artworkOnly
    if (want === spotifySent) return
    spotifySent = want
    clearTimeout(fallback)
    send(want ? 'spotify-lyrics:on' : 'spotify-lyrics:off')
    spotifyState = want ? 'waiting' : 'idle'
    // Use LRCLIB if Spotify does not answer.
    if (want) fallback = setTimeout(() => window.spotifyLyrics(false), 2500)
  }
  window.spotifyLyrics = (on, why, closed) => {
    clearTimeout(fallback)
    // Spotify is the main source: lyrics closed there close here too.
    if (closed) {
      spotifyState = 'idle'
      if (!lyrics.hidden) expand.click()
      return
    }
    const next = on ? 'on' : 'off'
    if (next === spotifyState || spotifyState === 'idle') return
    const was = spotifyState
    spotifyState = next
    if (on) {
      requested = true
      if (!reduced()) lyrics.animate([{opacity: 0}, {opacity: 1}], {duration: 260, easing: 'ease-out'})
      return
    }
    if (lyrics.hidden || !current) return
    if (why && was === 'on') notify(why)
    requested = false
    loadLines()
  }
  // Ease the lyrics pane closed instead of cutting it off.
  let closing = false
  document.addEventListener('click', e => {
    if (closing || automatic || lyrics.hidden || reduced() || !e.target.closest?.('#expand')) return
    e.stopPropagation()
    e.preventDefault()
    closing = true
    lyrics.animate([{opacity: 1, transform: 'none'}, {opacity: 0, transform: 'translateY(6px)'}],
      {duration: 180, easing: 'ease-in', fill: 'forwards'}).finished.then(a => {
      try { if (!lyrics.hidden) expand.click() } finally { closing = false }
      for (const anim of lyrics.getAnimations()) anim.cancel()
    })
  }, true)
  new MutationObserver(wantSpotify).observe(panel, {attributes: true, attributeFilter: ['hidden'], subtree: true})
  new MutationObserver(() => { wantSpotify(); updateClock() })
    .observe(document.documentElement, {attributes:true, attributeFilter:['data-layout']})
  wantSpotify()
  // Clear is a Glass preference. Keep both sliders intact for regular Glass.
  const clearRow = document.createElement('label')
  const clearToggle = document.createElement('input')
  clearToggle.type = 'checkbox'
  clearToggle.id = 'clearGlass'
  clearRow.append(clearToggle, 'Clear')
  clearRow.title = 'Remove background tint and blur'
  get('#contrast').closest('label').before(clearRow)
  try { clearToggle.checked = localStorage.getItem('waves.glass.clear') === '1' } catch {}
  let backdrop
  const syncBackdrop = () => {
    const glass = panel.dataset.theme === 'glass'
    const clear = glass && clearToggle.checked
    clearRow.hidden = !glass
    panel.toggleAttribute('data-clear', clear)
    get('#density').disabled = get('#opacity').disabled = clear
    const next = glass && !clear ? 'backdrop:blur' : 'backdrop:none'
    if (next !== backdrop) send(backdrop = next)
  }
  clearToggle.onchange = () => {
    syncBackdrop()
    try { localStorage.setItem('waves.glass.clear', clearToggle.checked ? '1' : '0') } catch {}
  }
  new MutationObserver(syncBackdrop).observe(panel, {attributes:true, attributeFilter:['data-theme']})
  syncBackdrop()
  // Core says where Waves is docked ('corner', 'edge' or 'float') and the corner radii that
  // hug it, clockwise from top-left. The outline animates to them; see host.css.
  // grow: compass letters for where Waves has room to grow ('nw' = up and left). The player UI
  // can open panels that way with html[data-grow]; core keeps the opposite edges in place.
  window.setDock = (kind, radii, sides = '', grow = '') => {
    const root = document.documentElement
    root.dataset.dock = kind
    if (root.dataset.grow !== grow) root.dataset.grow = grow
    flush = sides
    root.dataset.flush = sides
    ;['tl', 'tr', 'br', 'bl'].forEach((c, i) => root.style.setProperty('--waves-r-' + c, radii[i] + 'px'))
  }
  // Core restores lyrics open or closed as part of an app's remembered spot.
  window.setLyrics = on => {
    lyricsWanted = on
    if (on) restoreLyrics()
    else if (!lyrics.hidden) temporarily(() => expand.click())
  }

  send('ready')

  // Idle and hover. After a while with no pointer over Waves, no keyboard focus and no open
  // panel or lyrics, Waves shrinks to its artwork with a thin progress line (html[data-state]
  // = idle, --waves-progress 0..1). Resting the pointer on it brings the controls back, and a
  // new song peeks for a few seconds. Core springs the window between the two sizes and keeps
  // its docked corner or edge still. Event driven: timers only, nothing read from the screen.
  // The player UI can restyle both states and switch the behaviour with window.setIdleMode.
  const IDLE_AFTER = 10000, RECHECK = 2000, HOVER_INTENT = 150, PEEK = 5000
  let idleTimer, hoverTimer, hovering = false, idleMode = true
  const root = document.documentElement
  root.dataset.state = 'active'
  const searchPanel = get('#search-panel')
  function busy() {
    return root.matches(':hover') || resizing || panel.hidden || artworkOnly || !lyrics.hidden ||
      !appearance.hidden || !sound.hidden || !library.hidden || !searchPanel.hidden ||
      root.dataset.layout === 'banner' || !!panel.querySelector(':focus-visible')
  }
  function setIdle(next) {
    if (idle === next) return
    idle = next
    root.dataset.state = idle ? 'idle' : 'active'
    // Tell core first, so it springs this change instead of jumping.
    send(idle ? 'state:idle' : 'state:active')
    measure()
    fitTitles()
  }
  function armIdle(delay = IDLE_AFTER) {
    clearTimeout(idleTimer)
    if (!idleMode) return
    idleTimer = setTimeout(function check() {
      if (idle) return
      if (busy()) idleTimer = setTimeout(check, RECHECK)
      else setIdle(true)
    }, delay)
  }
  function wake() {
    clearTimeout(hoverTimer)
    setIdle(false)
    armIdle()
  }
  function peek() {
    setIdle(false)
    armIdle(PEEK)
  }
  document.addEventListener('pointerover', () => {
    if (hovering) return
    hovering = true
    // A pointer passing over the tile on its way elsewhere doesn't open it.
    if (idle) hoverTimer = setTimeout(wake, HOVER_INTENT)
  })
  document.addEventListener('mouseleave', () => {
    hovering = false
    clearTimeout(hoverTimer)
    armIdle()
  })
  document.addEventListener('keydown', wake, true)
  window.setIdleMode = on => {
    idleMode = !!on
    if (idleMode) armIdle()
    else wake()
  }
  armIdle()
})()
