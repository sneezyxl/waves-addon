// Exercise the actual embedded player, including a taller menu, before confirming IPC.
;(async () => {
  window.ipc.postMessage('smoke-fail:begin')
  const get = selector => document.querySelector(selector)
  const wait = ms => new Promise(resolve => setTimeout(resolve, ms))
  async function fits(selectors) {
    for (let n = 0; n < 40; n++) {
      await wait(50)
      const card = get('main').getBoundingClientRect()
      if (Math.abs(innerWidth - 390) <= 2 && document.compatMode === 'CSS1Compat' && card.left === 0 && card.top === 0 &&
          Math.abs(card.width - innerWidth) <= 1 && card.height <= innerHeight + 1 &&
          selectors.every(selector => {
            const r = get(selector).getBoundingClientRect()
            return r.width > 0 && r.height > 0 && r.left >= 4 && r.right <= innerWidth - 4 &&
              r.top >= 4 && r.bottom <= innerHeight - 4
          })) return true
    }
    return false
  }
  // Name the failing step so the CI log says where the layout broke.
  const fail = step => {
    const card = get('main').getBoundingClientRect()
    window.ipc.postMessage(`smoke-fail:${step}-w${innerWidth}-h${innerHeight}-card${Math.round(card.width)}x${Math.round(card.height)}at${Math.round(card.left)}`)
  }
  const player = ['#settings', '#player > input', 'footer span:last-child', '#play', '#next']
  if (get('h1').textContent !== 'Tides' || get('#play').title !== 'Pause' || !await fits(player)) return fail('step1')
  const baseline = innerHeight
  // Exercise the real native constraints and restore the saved card width at both zoom levels.
  function artworkClicks(count) {
    const art = get('header img:not([hidden])') || get('#placeholder')
    for (let detail = 1; detail <= count; detail++) {
      art.dispatchEvent(new PointerEvent('pointerdown', {bubbles:true, buttons:1}))
      art.dispatchEvent(new MouseEvent('click', {bubbles:true, detail}))
    }
  }
  artworkClicks(3)
  for (let n = 0; n < 40 && Math.abs(innerWidth - 88) > 2; n++) await wait(50)
  if (Math.abs(innerWidth - 88) > 2 || Math.abs(innerHeight - 88) > 2 ||
      get('#play').offsetWidth || get('header').offsetWidth < 85) return fail('artwork')
  artworkClicks(2)
  if (!await fits(player)) return fail('restore-artwork')
  setControls({shuffle:true,repeat:1,volume:[64,false]})
  if (get('#shuffle').disabled || !get('#repeat').classList.contains('one')) return fail('step2')
  get('#expand').click()
  if (!await fits(['#lyrics','#play']) || get('#lyrics p')?.textContent !== 'The tide rolls in') return fail('step3')
  // A new Spotify highlight changes times, not the visible recording.
  const lines = startMs => deliver({type:'lyrics_updated',payload:{trackId:'t1',
    lines:[{text:'First',startMs:0},{text:'Second',startMs}]}})
  const tick = (trackId,positionMs) => deliver({type:'timeline_tick',payload:{trackId,positionMs,playing:false}})
  tick('t1',12500)
  lines(210000)
  const first = get('#lyrics p')
  if (!first.matches('[aria-current]')) return fail('first')
  tick('old',0)
  lines(12000)
  if (first !== get('#lyrics p') || !first.nextElementSibling.matches('[aria-current]')) return fail('highlight')
  tick('t1',1000)
  if (!first.matches('[aria-current]')) return fail('rewind')
  const empty = trackId => deliver({type:'lyrics_updated',payload:{trackId,lines:[]}})
  empty('old')
  if (first !== get('#lyrics p')) return fail('stale')
  empty('t1')
  if (get('#lyrics button')) return fail('browser-search')
  lines(12000)
  if (get('#lyrics p')?.textContent !== 'First') return fail('recovered')
  get('#speaker').click()
  if (!await fits(['#volume','#mute']) || !get('#lyrics').hidden || get('#volume').value !== '64') return fail('step4')
  get('#speaker').click()
  if (!await fits(['#lyrics','#play']) || get('#lyrics p')?.textContent !== 'First') return fail('volume-return')
  get('#speaker').click()
  get('#settings').click()
  if (!await fits(['#quitPlayer'])) return fail('nested-settings')
  get('#settings').click()
  if (!await fits(['#volume','#mute']) || !get('#lyrics').hidden) return fail('nested-volume')
  get('#volume').dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))
  if (!await fits(['#lyrics','#play'])) return fail('escape-return')
  get('#save').click()
  if (!await fits(['#spotifySearch input','#liked','#lists']) || !get('#sound').hidden) return fail('step5')
  // Free corners resize both dimensions. Straight sides change width alone.
  const hoverEdge = (x,y) => get('main').dispatchEvent(new MouseEvent('mousemove',{bubbles:true,clientX:x,clientY:y}))
  hoverEdge(innerWidth-4,innerHeight-5)
  if (!/[se]/.test(document.documentElement.dataset.flush || '') && document.documentElement.dataset.edge !== 'se') return fail('diagonal-edge')
  hoverEdge(innerWidth-4,innerHeight/2)
  if ((document.documentElement.dataset.edge || '').length > 1) return fail('side-edge')
  hoverEdge(innerWidth/2,innerHeight/2)
  // Smoke uses synthetic results only. Keep a scrolled shelf through nested
  // panels and verify a late reply can still populate the interrupted view.
  const populate = view => window.shelfItems({view,from:0,done:true,items:
    Array.from({length:12}, (_,i) => ({kind:'track',name:'Song ' + i,sub:'Artist',id:'test' + i,i}))})
  get('#liked').click()
  populate('liked')
  if (!await fits(['#results','#liked','#lists'])) return fail('shelf-fit')
  if (!get('#moveGrip')?.getBoundingClientRect().width || get('#results').getBoundingClientRect().bottom > innerHeight + 1) return fail('library-bounds')
  get('#results').scrollTop = 90
  const offset = get('#results').scrollTop
  get('#speaker').click()
  if (!await fits(['#volume'])) return fail('shelf-volume')
  get('#volume').dispatchEvent(new KeyboardEvent('keydown',{key:'ArrowLeft',altKey:true,bubbles:true,cancelable:true}))
  if (!get('#save').title.startsWith('Back')) return fail('back-to-library')
  if (!await fits(['#results']) || !offset || Math.abs(get('#results').scrollTop-offset)>1 ||
      get('#liked').getAttribute('aria-pressed') !== 'true') return fail('shelf-scroll')
  get('#lists').click()
  window.shelfItems({view:'lists',error:'Library unavailable'})
  const retry = get('#results button')
  if (retry?.textContent !== 'Retry Playlists') return fail('playlist-retry')
  retry.click()
  if (get('#results').dataset.shelf !== 'lists' || !get('#results .searchStatus')) return fail('playlist-reload')
  get('#settings').click()
  if (!await fits(['#quitPlayer'])) return fail('shelf-settings')
  populate('lists')
  get('#settings').click()
  if (!await fits(['#lists','#results']) || get('#results').dataset.shelf !== 'lists' ||
      get('#results .result span')?.textContent !== 'Song 0') return fail('shelf-return')
  get('#save').click()
  if (!await fits(['#lyrics','#play'])) return fail('search-return')
  const original = get('#themes [aria-pressed=true]')
  get('#settings').click()
  function checkContrast(menu) {
    const get = selector => document.querySelector(selector)
    const panel = get('main')
    const canvas = document.createElement('canvas')
    canvas.width = canvas.height = 1
    const ctx = canvas.getContext('2d', {willReadFrequently:true})
    // Resolve color-mix and alpha through the browser's sRGB compositor.
    function luminance() {
      const [r,g,b] = Array.from(ctx.getImageData(0,0,1,1).data, v =>
        v <= 10 ? v / 3294.6 : ((v / 255 + .055) / 1.055) ** 2.4)
      return .2126*r + .7152*g + .0722*b
    }
    function paint(color, alpha = 1) {
      ctx.globalAlpha = alpha
      ctx.fillStyle = color
      ctx.fillRect(0,0,1,1)
    }
    const saved = [get('#opacity').value, get('#density').value, get('#contrast').checked]
    const original = get('#themes [aria-pressed=true]')
    function set(opacity,density,auto) {
      get('#opacity').value = opacity
      get('#density').value = density
      get('#contrast').checked = auto
      get('#opacity').dispatchEvent(new Event('input'))
    }
    let minimum = 21
    try {
      for (const mode of get('#themes').children) {
        if (mode.hidden || (!menu && !['glass','game'].includes(mode.value))) continue
        mode.click()
        const layered = !get('#surface').hidden
        const cases = layered ? [[0,0,true],[0,100,false],[50,50,true],[100,0,false],[100,100,true]] : [saved]
        for (const values of cases) {
          set(...values)
          const layer = getComputedStyle(panel,'::after')
          if (layered && (layer.content === 'none' || layer.pointerEvents !== 'none')) throw Error('menu-layer')
          const paper = layered ? layer.backgroundColor : getComputedStyle(panel).backgroundColor
          const labels = document.querySelectorAll(menu
            ? 'header, #settings, #appearance :is(button,label,output,.build span)'
            : 'h1, #artist, #album, footer, nav button, #lyrics p, #lyric-style button, #lyric-style small')
          for (const el of labels) {
            if (!el.getClientRects().length || el.disabled) continue
            const style = getComputedStyle(el)
            // Black and white bound any image behind this independent reading layer.
            for (const desktop of ['black','white']) {
              paint(desktop)
              paint(paper)
              paint(style.backgroundColor)
              const a = luminance() + .05
              paint(style.color, Number(style.opacity))
              const b = luminance() + .05
              const ratio = Math.max(a/b,b/a)
              minimum = Math.min(minimum, ratio)
              if (ratio < 4.5) throw Error('contrast-' + mode.value + '-' + (el.id || el.tagName) + '-' + ratio.toFixed(2))
            }
          }
        }
      }
    } finally {
      set(...saved)
      original.click()
    }
    return minimum
  }
  checkContrast(true)
  get('#themes [value=glass]').click()
  if (!await fits(['#settings', '#density', '#opacity', '#smooth', '#quitPlayer'])) return fail('step6')
  const clear = get('#clearGlass')
  const surface = get('#surface')
  const levels = () => [get('#density').value, get('#opacity').value].join('/')
  const savedLevels = levels()
  clear.click()
  if (!clear.checked || getComputedStyle(surface).display !== 'none' ||
      getComputedStyle(get('main'),'::after').display !== 'none' ||
      getComputedStyle(get('#appearance')).textShadow === 'none' ||
      !get('#opacity').disabled || !get('#density').disabled) return fail('clear-layers')
  get('#themes [value=game]').click()
  await Promise.resolve()
  if (!clear.closest('label').hidden || get('#opacity').disabled ||
      getComputedStyle(surface).display === 'none') return fail('clear-theme')
  get('#themes [value=glass]').click()
  await Promise.resolve()
  if (!clear.checked || !get('main').hasAttribute('data-clear')) return fail('clear-return')
  clear.click()
  if (levels() !== savedLevels || get('#density').disabled || get('#opacity').disabled ||
      getComputedStyle(surface).display === 'none' ||
      getComputedStyle(get('main'),'::after').display === 'none') return fail('clear-restore')
  get('#themes [value=game]').click()
  if (!await fits(['#opacity','#quitPlayer']) || !get('#scene-row').hidden) return fail('step7')
  original.click()
  get('#settings').click()
  if (!await fits(['#lyrics','#play'])) return fail('settings-return')

  checkContrast(false)
  get('#expand').click()
  await wait(300)
  if (!get('#lyrics').hidden) return fail('explicit-close')
  checkContrast(false)
  get('#speaker').click()
  get('#speaker').click()
  if (!get('#lyrics').hidden) return fail('stay-closed')
  if (!get('main').hasAttribute('data-paused')) return fail('pause-state')
  deliver({type:'timeline_tick',payload:{trackId:'t1',positionMs:1500,playing:true}})
  if (get('main').hasAttribute('data-paused')) return fail('wake-state')
  if (await fits(player)) {
    for (let n = 0; n < 40; n++) {
      if (Math.abs(innerHeight - baseline) <= 1) { get('#play').click(); return }
      await wait(50)
    }
    fail('baseline')
  } else fail('final')
})().catch(e => window.ipc.postMessage('smoke-fail:error-' + String(e && e.message || e).slice(0, 60)))
