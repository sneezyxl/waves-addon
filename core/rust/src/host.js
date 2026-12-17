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
  const receive = makePlayer(command => {
    if (!panel.hidden) send(JSON.stringify(command))
  })
  window.deliver = event => {
    if (!event) {
      panel.hidden = true
      waiting.hidden = false
      return
    }
    if (event.type === 'track_updated') {
      panel.hidden = false
      waiting.hidden = true
    }
    receive(event)
    if (event.type === 'track_updated') {
      for (const el of panel.querySelectorAll('header section > [title]')) {
        if (el.scrollWidth <= el.clientWidth) el.removeAttribute('title')
      }
    }
  }
  send('ready')
})()
