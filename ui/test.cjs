const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const {pathToFileURL} = require('node:url')
const {execFileSync} = require('node:child_process')
const {clock,theme} = require('./player.js')
assert.equal(clock(210000),'3:30')
for (let i=0;i<=255;i+=5) {
  assert.equal(theme([i,i,i]).ink,i>=120?'black':'white')
}
function browserTest() {
  const get = s => document.querySelector(s)
  function check(ok,message) { if (!ok) throw Error(message) }
  try {
    check(get('h1').textContent==='Tides' && get('img').naturalWidth,'art and title')
    const slider = get('#volume')
    get('#speaker').click()
    check(!get('#sound').hidden,'show volume')
    slider.value = 34
    slider.oninput()
    get('#mute').click()
    check(slider.value==='0' && get('output').value==='0%','mute')
    get('#expand').click()
    get('#mute').click()
    check(slider.value==='34' && ms===12500,'restore volume without seeking')
    get('#speaker').click()
    check(get('#sound').hidden,'hide volume')
    check(get('p[aria-current]').textContent==='The tide rolls in','active line')
    get('#play').click()
    check(playing,'play')
    get('#play').click()
    check(!playing,'pause')
    const seek = get('input')
    seek.value = 30000
    seek.oninput()
    seek.onchange()
    check(ms===30000 && currentLine()==='From the last train home','seek')
    function currentLine() { return get('p[aria-current]').textContent }
    get('#next').click()
    check(get('h1').textContent==='Afterglow' && ms===0,'next')
    receive({type:'lyrics_updated',payload:{trackId:'t1',lines:[]}})
    check(get('p').textContent==='Gold on the rooftops','stale lyrics')
    get('#next').click()
    check(get('#lyrics').textContent.includes('No synced'),'missing lyrics')
    get('#prev').click()
    check(index===1,'previous')
    get('#shuffle').click()
    get('#repeat').click()
    get('#repeat').click()
    check(shuffle && repeat===2,'modes')
    get('#expand').click()
    check(get('#lyrics').hidden,'collapse')
    document.title='PASS'
  } catch (e) { document.title='FAIL '+e.message }
}
const dir = fs.mkdtempSync(path.join(__dirname,'check-'))
try {
  const html = fs.readFileSync(path.join(__dirname,'index.html'),'utf8')
  const file = path.join(dir,'test.html')
  fs.writeFileSync(file,html.replace('<html lang="en">','<html lang="en"><base href="../">')
    .replace('</html>','<script>window.onload='+browserTest.toString()+'</script></html>'))
  const output = execFileSync(process.env.EDGE || 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
    ['--headless','--no-first-run','--user-data-dir='+path.join(dir,'profile'),'--dump-dom',pathToFileURL(file).href],
    {encoding:'utf8',timeout:20000,stdio:['ignore','pipe','ignore']})
  assert.equal(output.match(/<title>(.*?)<\/title>/)?.[1],'PASS')
  console.log('Player checks passed')
} finally {
  fs.rmSync(dir,{recursive:true,force:true,maxRetries:5})
}
