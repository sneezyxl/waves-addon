(() => {
  const cover = document.createElement('canvas')
  cover.width = cover.height = 128
  const ctx = cover.getContext('2d')
  ctx.fillStyle = '#563591'
  ctx.fillRect(0,0,128,128)
  const receiveBench = makePlayer(() => {})
  const player = document.querySelector('main')
  document.querySelector('#waiting').hidden = true
  player.hidden = false
  receiveBench({type:'track_updated', payload:{trackId:'t1',title:'Tides',artist:'North Pier',album:'Shore',durationMs:210000,artworkUrl:cover.toDataURL()}})
  let pos = 12000
  function tick() {
    pos += 1000
    receiveBench({type:'timeline_tick',payload:{trackId:'t1',positionMs:pos,playing:true}})
  }
  tick()
  setInterval(tick,1000)
  document.querySelector('img').decode().then(() => requestAnimationFrame(() => requestAnimationFrame(() => {
    if (document.querySelector('h1').textContent !== 'Tides' || document.querySelector('input').value !== '13000') throw Error('Unexpected player state')
    if (window.ipc) window.ipc.postMessage('ready')
    else window.chrome.webview.postMessage('ready')
  })))
})()
