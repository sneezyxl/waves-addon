// Private host lifecycle. Only contract commands cross from the page to Windows.
(() => {
  const panel = document.querySelector('main')
  const waiting = document.getElementById('waiting')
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
