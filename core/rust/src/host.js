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
  appearance.append(quit)
  quit.onclick = document.querySelector('#quitWaiting').onclick = () => send('close')
  settings.addEventListener('click', () => {
    settings.title = appearance.hidden ? 'Appearance settings' : 'Done'
    settings.setAttribute('aria-label', settings.title)
  })

  // Measure content independently of the current viewport height to allow shrinking.
  let lastHeight = 0
  const measure = () => {
    const card = panel.hidden ? waiting : panel
    const content = panel.hidden ? document.querySelector('#quitWaiting') : document.querySelector('#player')
    const bottom = content.getBoundingClientRect().bottom - card.getBoundingClientRect().top
    const height = Math.max(228, Math.ceil(bottom + parseFloat(getComputedStyle(card).paddingBottom)))
    if (height !== lastHeight) {
      lastHeight = height
      send('height:' + height)
    }
  }
  const observer = new ResizeObserver(measure)
  for (const el of [waiting, document.querySelector('#player'), appearance]) observer.observe(el)
  document.addEventListener('mousedown', event => {
    if (event.button === 0 && event.target.closest('header,#waiting') &&
        !event.target.closest('button,input')) send('drag')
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
  let current = null, requested = false, active = false
  let anchor = null, timer
  function stopClock() { clearInterval(timer); anchor = null }
  function updateClock() {
    clearInterval(timer)
    if (!lyrics.hidden && anchor?.playing && appearance.hidden) {
      timer = setInterval(() => {
        const positionMs = Math.min(current.durationMs, Math.round(anchor.positionMs + performance.now() - anchor.at))
        receive({type:'timeline_tick',payload:{trackId:current.trackId,playing:true,positionMs}})
      }, 100)
    }
  }

  // User-initiated Spotify handoffs. Never claim the account was modified.
  save.title = save.ariaLabel = 'Search, save or browse in Spotify'
  library.removeAttribute('aria-labelledby')
  library.ariaLabel = 'Open in Spotify'
  library.onsubmit = e => e.preventDefault()
  library.innerHTML = '<div id="spotifySearch"><input aria-label="Search Spotify" maxlength="120" required><button type="button">Search</button></div>' +
    '<div><button type="button" id="browse">Browse</button><button type="button" id="liked">Liked Songs</button><button type="button" id="lists">Playlists</button></div>' +
    '<small>Opens Spotify. Save the song or add it to a playlist there.</small>'
  const query = get('#spotifySearch input')
  query.onkeydown = e => { if (e.key === 'Enter') get('#spotifySearch button').click() }
  get('#spotifySearch button').onclick = e => {
    e.preventDefault()
    if (query.value.trim()) send('spotify:search:' + query.value.trim())
  }
  get('#browse').onclick = () => send('spotify:home')
  get('#liked').onclick = () => send('spotify:liked')
  get('#lists').onclick = () => send('spotify:library')
  function closeExtras(except) {
    for (const [button,box] of [[save,library],[speaker,sound],[expand,lyrics]]) {
      if (button !== except && !box.hidden) button.click()
    }
  }
  save.onclick = () => {
    if (library.hidden) closeExtras(save)
    library.hidden = !library.hidden
    save.setAttribute('aria-expanded',String(!library.hidden))
    if (!library.hidden) {
      query.value = [current?.title,current?.artist].filter(Boolean).join(' ').slice(0,120)
      query.select()
    }
  }
  settings.addEventListener('click', () => { if (!appearance.hidden) closeExtras() })
  speaker.onclick = () => {
    if (sound.hidden) closeExtras(speaker)
    sound.hidden = !sound.hidden
    speaker.setAttribute('aria-expanded',String(!sound.hidden))
    if (!sound.hidden) level.focus()
  }
  document.addEventListener('keydown', e => {
    if (e.key === 'Escape' && appearance.hidden) closeExtras()
  })
  level.ariaLabel = 'Spotify Windows mixer volume'
  function paintVolume(n) {
    level.value = n
    level.nextElementSibling.value = n + '%'
    level.style.setProperty('--progress', n + '%')
  }
  level.oninput = () => paintVolume(level.valueAsNumber)
  level.onchange = () => send('volume:' + level.value)
  get('#mute').onclick = () => send('mute')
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
    const [n,muted] = state.volume || [0,false]
    speaker.disabled = !state.volume
    speaker.title = !state.volume ? 'Spotify mixer unavailable on default output' : 'Spotify volume ' + n + '%'
    get('#mute').textContent = muted ? 'Unmute' : 'Mute'
    get('#waves').setAttribute('d', muted || !n ? 'M16 10l5 5m0-5-5 5' : 'M16 8q4 4 0 8M19 5q7 7 0 14')
    if (!level.matches(':active')) paintVolume(n)
    if (!state.volume && !sound.hidden) speaker.onclick()
  }
  window.setControls({})

  function loadLines() {
    if (requested || !current || lyrics.hidden) return
    if (!active) {
      const permit = document.createElement('button')
      permit.id = 'fetchLyrics'
      permit.textContent = 'Load synced lyrics'
      permit.onclick = () => { active = true; loadLines() }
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
  get('#themes [value=game]').textContent = 'Adaptive art'
  get('#themes [value=game]').title = 'Tint the transparent background from the current cover'
  get('#scene-row').hidden = true
  cover.addEventListener('load', () => queueMicrotask(() => get('#scene').onchange()))
  cover.addEventListener('error', () => get('#scene').onchange())
  expand.addEventListener('click', () => {
    if (!lyrics.hidden) { closeExtras(expand); loadLines() }
    else active = false
    updateClock()
  })
  window.deliver = event => {
    if (!event) {
      closeExtras()
      stopClock()
      current = null
      panel.hidden = true
      waiting.hidden = false
      return
    }
    if (event.type === 'track_updated') {
      panel.hidden = false
      waiting.hidden = true
    }
    const p = event.payload
    const changed = event.type === 'track_updated' && current?.trackId !== p.trackId
    if (changed) {
      stopClock()
      current = p
      requested = false
      if (!library.hidden) save.click()
    }
    if (event.type === 'lyrics_updated' && p.trackId === current?.trackId) requested = true
    receive(event)
    if (changed) {
      get('#scene').onchange()
      loadLines()
    }
    if (event.type === 'timeline_tick') {
      anchor = {...p,at:performance.now()}
      updateClock()
    }
    if (event.type === 'track_updated') {
      for (const el of panel.querySelectorAll('header section > [title]')) {
        if (el.scrollWidth <= el.clientWidth) el.removeAttribute('title')
      }
    }
  }
  send('ready')
})()
