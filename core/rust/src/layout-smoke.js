// Exercise the actual embedded player, including a taller menu, before confirming IPC.
;(async () => {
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
  const player = ['#settings', '#player > input', 'footer span:last-child', '#play', '#next']
  if (get('h1').textContent !== 'Tides' || get('#play').title !== 'Pause' || !await fits(player)) return
  const baseline = innerHeight
  const original = get('#themes [aria-pressed=true]')
  get('#settings').click()
  get('#themes [value=glass]').click()
  if (!await fits(['#settings', '#density', '#opacity', '#smooth', '#quitPlayer'])) return
  original.click()
  get('#settings').click()
  if (await fits(player)) {
    for (let n = 0; n < 40; n++) {
      if (Math.abs(innerHeight - baseline) <= 1) { get('#play').click(); return }
      await wait(50)
    }
  }
})()
