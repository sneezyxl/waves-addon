// Local playback simulation. Shuffle and repeat stay outside the IPC protocol.
// Synthetic scenery only. No screen capture or game access.
const scenery = document.createElement('canvas')
scenery.id = 'scenery'
scenery.width = 1200
scenery.height = 800
scenery.setAttribute('aria-hidden','true')
document.body.append(scenery)

function drawScene(name) {
  const [sky,horizon,ridge,pines] = {
    Forest:['#255962','#aac286','#365f50','#102f2b'],
    Snow:['#a2c9e9','#fffcef','#c2d7e9','#7093ac'],
    Canyon:['#b65738','#ffca75','#a43d27','#552033'],
    Night:['#0a1028','#514473','#252246','#0b1228']
  }[name]
  const c = scenery.getContext('2d')
  const gradient = c.createLinearGradient(0,0,0,480)
  gradient.addColorStop(0,sky)
  gradient.addColorStop(1,horizon)
  c.fillStyle = gradient
  c.fillRect(0,0,1200,800)
  c.fillStyle = '#fff6cf'
  c.beginPath()
  c.arc(920,143,55,0,Math.PI*2)
  c.fill()
  for (let layer=0;layer<5;layer++) {
    c.fillStyle = layer < 3 ? ridge : pines
    c.globalAlpha = .45 + layer*.13
    c.beginPath()
    c.moveTo(0,800)
    for (let x=0;x<=1200;x+=20) {
      const y = 235 + layer*94 + 72*Math.sin(x/127+layer*3) + 27*Math.sin(x/36+layer)
      c.lineTo(x,y + 10*Math.cos(x*layer))
    }
    c.lineTo(1200,800)
    c.fill()
  }
  c.globalAlpha = 1
  // Average the area behind the top-centered player, excluding its own UI.
  const width = Math.min(1200,390*1200/innerWidth)
  const height = Math.min(800,300*800/innerHeight)
  const probe = document.createElement('canvas').getContext('2d')
  probe.imageSmoothingQuality = 'high'
  probe.drawImage(scenery,(1200-width)/2,0,width,height,0,0,1,1)
  return Array.from(probe.getImageData(0,0,1,1).data.slice(0,3))
}

function landscape(sky,sea,sun) {
  const canvas = document.createElement('canvas')
  canvas.width = canvas.height = 400
  const c = canvas.getContext('2d')
  c.fillStyle = sky
  c.fillRect(0,0,400,400)
  c.fillStyle = sun
  c.beginPath()
  c.arc(245,155,85,0,Math.PI*2)
  c.fill()
  c.fillStyle = sea
  for (let i=0;i<6;i++) {
    c.globalAlpha = .35 + i*.12
    c.beginPath()
    c.moveTo(0,400)
    for (let x=0;x<=400;x++) {
      c.lineTo(x,195+i*30+24*Math.sin(x/80+i)+8*Math.cos(x/32+i))
    }
    c.lineTo(400,400)
    c.fill()
  }
  return canvas.toDataURL()
}

const tracks = [
  {trackId:'t1',title:'Tides',artist:'North Pier',album:'Shore',durationMs:210000,
    artworkUrl:landscape('#86cdc8','#103452','#fff5be')},
  {trackId:'t2',title:'Afterglow',artist:'North Pier',album:'Last Light',durationMs:183000,
    artworkUrl:landscape('#ffb590','#762443','#ffe8b3')},
  {trackId:'t3',title:'Midnight Ferry',artist:'North Pier',album:'Crossings',durationMs:243000,
    artworkUrl:landscape('#554880','#120e38','#dcd6ff')}
]
for (const [category,title,artist,album,sky,sea] of [
  ['Music','Sunbreak','Low Tide','Harbor','#efc15d','#673441'],
  ['Podcasts','Field Notes','June Reed','The Sound of Rain','#72ac74','#143334'],
  ['Podcasts','After Hours','Theo Grey','Night Trains','#bd71a3','#422750'],
  ['Audiobooks','The Glass Sea','Eden Park','Chapter 1','#518cca','#142651'],
  ['Audiobooks','Northbound','Lee Vale','Chapter 1','#e37c52','#502b22']
]) {
  tracks.push({trackId:title,category,title,artist,album,durationMs:category==='Music'?195000:1420000,
    artworkUrl:landscape(sky,sea,'#fff2ce')})
}
const verses = [
  ['The tide rolls in','And the harbor lights glow','We count the waves','From the last train home','Salt on the windows','Blue on the line','I hear the water','Keeping time'],
  ['Gold on the rooftops','Embers in the bay','Hold the horizon','For one more day'], []
]
// Preview-only cues in ms relative to each line. Last number ends the final word.
// Keep these local until the shared contract supports word timing.
const tideCues = [
  [0,480,1950,2760,4090], [0,350,650,2020,2970,4340],
  [0,670,1610,2040,4200], [0,460,780,1450,2420,4380],
  [0,920,1400,1790,3990], [0,990,1420,1850,4230],
  [0,370,1630,2170,4310], [0,1870,3940]
]
const demo = location.hash === '#karaoke' || document.documentElement.hasAttribute('data-karaoke-demo')
const lyricPane = document.querySelector('#lyrics')
const progress = document.querySelector('#player > input')
const styleBar = document.createElement('div')
styleBar.id = 'lyric-style'
styleBar.innerHTML = '<div role="group" aria-label="Lyrics style"><button aria-pressed="true">Classic</button>' +
  '<button aria-pressed="false">Karaoke</button></div><small></small>'
lyricPane.before(styleBar)
const [classic, karaoke] = styleBar.querySelectorAll('button')
const timingLabel = styleBar.querySelector('small')
const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)')
let activeRow, cues, frame, demoLines = []

function estimateCues(words, duration) {
  // Leave room for a breath. A long instrumental break shouldn't stretch a word.
  const weights = words.map(word => Math.sqrt(word.length))
  const total = weights.reduce((a,b) => a+b, 0)
  const end = Math.min(duration * .85, total * 520)
  let elapsed = 0
  return [0, ...weights.map(weight => Math.round(end * (elapsed += weight) / total))]
}

function clearWords() {
  if (activeRow) activeRow.textContent = activeRow.textContent
  activeRow = null
  cancelAnimationFrame(frame)
}

function paintWords(time) {
  const smooth = !reducedMotion.matches && document.querySelector('#smooth').checked
  for (let i = 0; i < activeRow.children.length; i++) {
    const fraction = (time - cues[i]) / Math.max(1, cues[i+1] - cues[i])
    const fill = smooth ? Math.max(0, Math.min(1, fraction)) : Number(fraction >= 0)
    const word = activeRow.children[i]
    const value = (fill * 100).toFixed(1) + '%'
    if (word.style.getPropertyValue('--fill') !== value) word.style.setProperty('--fill', value)
  }
}

function syncWords() {
  cancelAnimationFrame(frame)
  const enabled = karaoke.getAttribute('aria-pressed') === 'true'
  const row = enabled && !lyricPane.hidden && lyricPane.querySelector('p[aria-current]')
  if (activeRow !== row) {
    clearWords()
    if (!row) return
    const i = Array.prototype.indexOf.call(lyricPane.children, row)
    const line = demoLines[i]
    if (!line || line.text !== row.textContent) return
    const words = line.text.split(' ')
    const duration = (demoLines[i+1]?.startMs ?? tracks[index].durationMs) - line.startMs
    const offsets = index === 0 ? tideCues[i % tideCues.length] : estimateCues(words, duration)
    if (offsets.length !== words.length + 1 || duration <= 0) return
    cues = offsets.map(t => line.startMs + Math.min(t, duration))
    activeRow = row
    row.replaceChildren()
    words.forEach((word, n) => {
      const span = document.createElement('span')
      span.textContent = word
      if (n) row.append(' ')
      row.append(span)
    })
  }
  if (!activeRow) return
  const position = progress.valueAsNumber
  paintWords(position)
  if (!playing || position !== ms || position >= cues.at(-1) || reducedMotion.matches ||
      !document.querySelector('#smooth').checked) return
  const start = performance.now()
  function animate(now) {
    paintWords(position + Math.max(0, now - start))
    frame = requestAnimationFrame(animate)
  }
  frame = requestAnimationFrame(animate)
}

function selectStyle(enabled) {
  classic.setAttribute('aria-pressed',String(!enabled))
  karaoke.setAttribute('aria-pressed',String(enabled))
  timingLabel.textContent = enabled ? (index === 0 ? 'Sample cues' : 'Estimated timing') : 'Line timing'
  syncWords()
}
classic.onclick = () => selectStyle(false)
karaoke.onclick = () => selectStyle(true)
let index = 0, ms = 12500, playing = false, shuffle = false, repeat = 0
let last = performance.now()
const historyStack = []
const receive = makePlayer(({type,payload}) => {
  if (type === 'player_next') move(1)
  if (type === 'player_prev') move(-1)
  if (type === 'player_toggle_play') playing = !playing
  if (type === 'player_seek') ms = payload.positionMs
  last = performance.now()
  tick()
}, drawScene)
progress.addEventListener('input', syncWords)
document.querySelector('#expand').addEventListener('click', syncWords)
function tick() {
  receive({type:'timeline_tick',payload:{trackId:tracks[index].trackId,positionMs:ms,playing}})
  syncWords()
}
function loadTrack() {
  const track = tracks[index], verse = verses[index] ?? []
  if (demo && !ms && verse.length) ms = 12000
  for (const card of catalog.children) {
    if (card.dataset.id === track.trackId) card.setAttribute('aria-current','true')
    else card.removeAttribute('aria-current')
  }
  setLibraryOpen(false)
  showSaved(track)
  receive({type:'track_updated',payload:track})
  const lines = verse.length ? Array.from({length:Math.ceil((track.durationMs-12000)/5000)},
    (_,i) => ({startMs:12000+i*5000,text:verse[i%verse.length]})) : []
  demoLines = lines
  styleBar.hidden = !lines.length
  receive({type:'lyrics_updated',payload:{trackId:track.trackId,lines}})
  selectStyle(karaoke.getAttribute('aria-pressed') === 'true')
  tick()
}
function move(direction) {
  if (direction < 0) index = historyStack.pop() ?? (index+tracks.length-1)%tracks.length
  else {
    historyStack.push(index)
    index = (index + 1 + (shuffle ? Math.floor(Math.random()*(tracks.length-1)) : 0))%tracks.length
  }
  ms = 0
  loadTrack()
}
const shuffleButton = document.querySelector('#shuffle')
shuffleButton.onclick = () => {
  shuffle = !shuffle
  shuffleButton.setAttribute('aria-pressed',String(shuffle))
}
const repeatButton = document.querySelector('#repeat')
repeatButton.onclick = () => {
  repeat = (repeat+1)%3
  repeatButton.classList.toggle('one',repeat === 2)
  repeatButton.setAttribute('aria-pressed',String(!!repeat))
  repeatButton.title = repeatButton.ariaLabel = ['Repeat off','Repeat all','Repeat one'][repeat]
}
document.querySelectorAll('button[aria-label]').forEach(button => button.title = button.ariaLabel)

// Local until the host can report and change Spotify volume.
const speaker = document.querySelector('#speaker')
const sound = document.querySelector('#sound')
const volume = document.querySelector('#volume')
const mute = document.querySelector('#mute')
let lastAudible = volume.valueAsNumber
function updateVolume() {
  const level = volume.valueAsNumber
  if (level) lastAudible = level
  const label = level + '%'
  volume.style.setProperty('--progress', label)
  volume.setAttribute('aria-valuetext', label)
  sound.querySelector('output').value = label
  mute.textContent = level ? 'Mute' : 'Unmute'
  speaker.title = speaker.ariaLabel = 'Preview volume ' + label
  document.querySelector('#waves').setAttribute('d', !level ? 'M16 10l5 5m0-5-5 5' :
    'M16 9q3 3 0 6' + (level > 50 ? 'M19 6q6 6 0 12' : ''))
}
speaker.onclick = () => {
  sound.hidden = !sound.hidden
  speaker.setAttribute('aria-expanded', String(!sound.hidden))
  if (!sound.hidden) volume.focus()
}
sound.onkeydown = event => {
  if (event.key === 'Escape') {
    speaker.click()
    speaker.focus()
  }
}
volume.oninput = updateVolume
mute.onclick = () => {
  volume.value = volume.valueAsNumber ? 0 : lastAudible
  updateVolume()
}
updateVolume()

// Preview library uses fixture IDs only. Core track IDs may change on replay.
const library = document.querySelector('#library')
const save = document.querySelector('#save')
const choices = [...library.querySelectorAll('input')]
const storageKey = 'waves.preview.library.v1'
let saved = {}
try {
  const data = JSON.parse(localStorage.getItem(storageKey))
  if (data && typeof data === 'object') saved = data
} catch { /* Storage may be unavailable in a local file preview. */ }

function showSaved(track) {
  const selected = saved[track.trackId]
  for (const box of choices) box.checked = Array.isArray(selected) && selected.includes(box.value)
  const active = choices.some(box => box.checked)
  save.classList.toggle('saved',active)
  save.querySelector('path').setAttribute('d',active ? 'M5 12l5 5 9-10' : 'M7 12h10M12 7v10')
  save.title = save.ariaLabel = active ? 'Edit saved playlists and Liked Songs' : 'Save to Liked Songs or playlists'
}
function setLibraryOpen(open) {
  library.hidden = !open
  save.setAttribute('aria-expanded',String(open))
  if (open) {
    showSaved(tracks[index])
    document.querySelector('#library-title').textContent = 'Save “' + tracks[index].title + '” to'
    choices[0].focus({preventScroll:true})
  } else if (library.contains(document.activeElement)) {
    save.focus()
  }
}
save.onclick = () => setLibraryOpen(library.hidden)
library.querySelector('[value=cancel]').onclick = () => setLibraryOpen(false)
library.onkeydown = event => {
  if (event.key === 'Escape') setLibraryOpen(false)
}
library.onsubmit = event => {
  event.preventDefault()
  const track = tracks[index]
  saved[track.trackId] = choices.filter(box => box.checked).map(box => box.value)
  try {
    localStorage.setItem(storageKey,JSON.stringify(saved))
  } catch {
    library.querySelector('small').textContent = 'Preview only · Saved for this session'
  }
  showSaved(track)
  setLibraryOpen(false)
}
const categories = document.querySelector('#categories')
const nowPlaying = document.querySelector('#now')
const catalog = document.querySelector('#catalog')
const player = document.querySelector('#player')
const toggle = document.querySelector('#search-toggle')
const panel = document.querySelector('#search-panel')
const query = document.querySelector('#query')
const results = document.querySelector('#results')
const recentKey = 'waves.preview.recent.v1'
let recent = []
try {
  const ids = JSON.parse(localStorage.getItem(recentKey))
  if (Array.isArray(ids)) recent = ids.filter(id => tracks.some(t => t.trackId === id)).slice(0,5)
} catch { /* Recent results still work for this session. */ }

function playItem(i) {
  nowPlaying.click()
  nowPlaying.focus()
  if (i !== index) {
    historyStack.push(index)
    index = i
    ms = 0
    loadTrack()
  }
  playing = true
  last = performance.now()
  tick()
}

function renderResults() {
  const term = query.value.trim().toLowerCase()
  const matches = term
    ? tracks.filter(t => [t.title,t.artist,t.album].some(value => value.toLowerCase().includes(term)))
    : recent.map(id => tracks.find(t => t.trackId === id))
  document.querySelector('#search-status').textContent = term
    ? (matches.length ? 'Search results' : 'No matches. Try another title, artist or album.')
    : (matches.length ? 'Recent searches' : 'No recent searches. Try “North Pier”.')
  results.replaceChildren()
  results.scrollTop = 0
  for (const track of matches) {
    const row = document.createElement('button')
    const art = new Image()
    art.alt = ''
    art.src = track.artworkUrl
    const text = document.createElement('span')
    const title = document.createElement('strong')
    title.textContent = track.title
    const detail = document.createElement('small')
    detail.textContent = track.artist + ' · ' + track.album
    text.append(title,detail)
    row.append(art,text)
    row.onclick = () => {
      recent = [track.trackId,...recent.filter(id => id !== track.trackId)].slice(0,5)
      try { localStorage.setItem(recentKey,JSON.stringify(recent)) } catch { /* Session only. */ }
      playItem(tracks.indexOf(track))
    }
    results.append(row)
  }
}

function setSearch(open) {
  panel.hidden = !open
  toggle.setAttribute('aria-expanded',String(open))
  player.hidden = open || !nowPlaying.hasAttribute('aria-current')
  catalog.hidden = open || !player.hidden
  if (open) {
    query.value = ''
    renderResults()
    query.focus()
  } else toggle.focus()
}
toggle.onclick = () => setSearch(panel.hidden)
document.querySelector('#close-search').onclick = () => setSearch(false)
query.oninput = renderResults
panel.onkeydown = event => {
  if (event.isComposing) return
  if (event.key === 'Escape') {
    event.preventDefault()
    setSearch(false)
  } else if (event.target === query && event.key === 'Enter') {
    results.firstElementChild?.click()
  }
}
for (const button of categories.querySelectorAll('button:not(#search-toggle)')) {
  button.onclick = () => {
    if (!panel.hidden) {
      setSearch(false)
      button.focus()
    }
    categories.querySelector('[aria-current]').removeAttribute('aria-current')
    button.setAttribute('aria-current','page')
    player.hidden = button !== nowPlaying
    catalog.hidden = button === nowPlaying
    catalog.replaceChildren()
    if (catalog.hidden) return
    tracks.forEach((track,i) => {
      if (button.textContent !== 'All' && button.textContent !== (track.category ?? 'Music')) return
      const card = document.createElement('button')
      card.dataset.id = track.trackId
      if (i === index) card.setAttribute('aria-current','true')
      const art = new Image()
      art.alt = ''
      art.src = track.artworkUrl
      const title = document.createElement('span')
      title.textContent = track.title
      card.append(art,title)
      card.onclick = () => playItem(i)
      catalog.append(card)
    })
  }
}
loadTrack()
if (demo) {
  document.querySelector('#expand').click()
  karaoke.click()
  document.querySelector('#play').click()
}
setInterval(() => {
  if (!playing) return
  const now = performance.now()
  ms += Math.floor(now-last)
  last = now
  if (ms >= tracks[index].durationMs) {
    if (repeat === 2) ms = 0
    else if (!repeat && index === tracks.length-1) { playing = false; ms = 0 }
    else move(1)
  }
  tick()
},50)
