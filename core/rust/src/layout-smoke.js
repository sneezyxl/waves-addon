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
  get('#save').click()
  if (!await fits(['#lyrics','#play'])) return fail('search-return')
  const original = get('#themes [aria-pressed=true]')
  get('#settings').click()
  get('#themes [value=glass]').click()
  if (!await fits(['#settings', '#density', '#opacity', '#smooth', '#quitPlayer'])) return fail('step6')
  get('#themes [value=game]').click()
  if (!await fits(['#opacity','#quitPlayer']) || !get('#scene-row').hidden) return fail('step7')
  original.click()
  get('#settings').click()
  if (!await fits(['#lyrics','#play'])) return fail('settings-return')
  get('#expand').click()
  await wait(300)
  if (!get('#lyrics').hidden) return fail('explicit-close')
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
