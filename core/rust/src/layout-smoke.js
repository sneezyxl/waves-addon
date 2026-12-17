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
  setControls({shuffle:true,repeat:1,volume:[64,false]})
  if (get('#shuffle').disabled || !get('#repeat').classList.contains('one')) return fail('step2')
  get('#expand').click()
  if (!await fits(['#lyrics','#play']) || get('#lyrics p')?.textContent !== 'The tide rolls in') return fail('step3')
  get('#speaker').click()
  if (!await fits(['#volume','#mute']) || !get('#lyrics').hidden || get('#volume').value !== '64') return fail('step4')
  get('#save').click()
  if (!await fits(['#spotifySearch input','#liked','#lists']) || !get('#sound').hidden) return fail('step5')
  get('#save').click()
  const original = get('#themes [aria-pressed=true]')
  get('#settings').click()
  get('#themes [value=glass]').click()
  if (!await fits(['#settings', '#density', '#opacity', '#smooth', '#quitPlayer'])) return fail('step6')
  get('#themes [value=game]').click()
  if (!await fits(['#opacity','#quitPlayer']) || !get('#scene-row').hidden) return fail('step7')
  original.click()
  get('#settings').click()
  if (await fits(player)) {
    for (let n = 0; n < 40; n++) {
      if (Math.abs(innerHeight - baseline) <= 1) { get('#play').click(); return }
      await wait(50)
    }
    fail('baseline')
  } else fail('final')
})().catch(e => window.ipc.postMessage('smoke-fail:error-' + String(e && e.message || e).slice(0, 60)))
