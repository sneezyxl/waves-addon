// Private host lifecycle. Only contract commands cross from the page to Windows.
(() => {
  const panel = document.querySelector('main')
  const waiting = document.getElementById('waiting')
  document.querySelector('#closeWaves').onclick = () => window.close()
  const notice = document.querySelector('#notice')
  let timeout
  window.showNotice = text => {
    clearTimeout(timeout)
    notice.textContent = text
    notice.hidden = false
    timeout = setTimeout(() => { notice.hidden = true }, 1800)
  }
  const receive = makePlayer(command => {
    if (!panel.hidden) window.chrome.webview.postMessage(command)
  })
  window.showWaiting = () => {
    panel.hidden = true
    waiting.hidden = false
  }
  window.chrome.webview.addEventListener('message', ({data}) => {
    if (data.type === 'track_updated') {
      panel.hidden = false
      waiting.hidden = true
    }
    receive(data)
  })
})()
