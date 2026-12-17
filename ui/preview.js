// Local playback simulation. Shuffle and repeat stay outside the IPC protocol.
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
const verses = [
  ['The tide rolls in','And the harbor lights glow','We count the waves','From the last train home','Salt on the windows','Blue on the line','I hear the water','Keeping time'],
  ['Gold on the rooftops','Embers in the bay','Hold the horizon','For one more day'], []
]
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
})
function tick() {
  receive({type:'timeline_tick',payload:{trackId:tracks[index].trackId,positionMs:ms,playing}})
}
function loadTrack() {
  const track = tracks[index], verse = verses[index]
  receive({type:'track_updated',payload:track})
  const lines = verse.length ? Array.from({length:Math.ceil((track.durationMs-12000)/5000)},
    (_,i) => ({startMs:12000+i*5000,text:verse[i%verse.length]})) : []
  receive({type:'lyrics_updated',payload:{trackId:track.trackId,lines}})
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
document.querySelectorAll('button').forEach(button => button.title = button.ariaLabel)
loadTrack()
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
