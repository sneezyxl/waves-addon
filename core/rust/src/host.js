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
  document.querySelector('#closeWaves').onclick = () => send('close')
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
  }
  send('ready')
})()
