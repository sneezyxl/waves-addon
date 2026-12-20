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
    const panel = get('main'), gear = get('#settings'), density = get('#density')
    const [album,light,dark,system,glass] = get('#themes').children
    check(panel.dataset.theme==='album' && get('#appearance').hidden,'default album theme')
    gear.click()
    light.click()
    check(panel.dataset.theme==='light','light theme')
    dark.click()
    check(panel.dataset.theme==='dark','dark theme')
    system.click()
    check(panel.dataset.theme===(matchMedia('(prefers-color-scheme: dark)').matches?'dark':'light'),'system theme')
    glass.click()
    check(!get('#glass-options').hidden && !get('#frost').hidden,'glass artwork')
    const tint = panel.style.getPropertyValue('--tint')
    density.value = 85
    density.oninput()
    check(+panel.style.getPropertyValue('--tint') > +tint && get('#glass-options output').value==='85%','density')
    const prefs = JSON.parse(localStorage.getItem('waves.appearance.v1'))
    check(prefs.mode==='glass' && prefs.density===85,'stored appearance')
    const alpha = get('#opacity'), surface = get('#surface'), scene = get('#scene')
    alpha.value = 0
    alpha.oninput()
    check(getComputedStyle(surface).opacity==='0' && getComputedStyle(panel).backgroundColor==='rgba(0, 0, 0, 0)','clear background')
    check(getComputedStyle(get('#play')).opacity==='1' && !get('#scenery').hidden,'controls stay visible')
    get('[value=game]').click()
    scene.value = 'Snow'
    scene.onchange()
    const snow = panel.style.getPropertyValue('--surface')
    check(panel.style.getPropertyValue('--ink')==='black','snow contrast')
    get('#contrast').click()
    check(panel.style.getPropertyValue('--ink')==='white','manual contrast')
    get('#contrast').click()
    get('#smooth').click()
    check(!panel.classList.contains('smooth'),'disable transitions')
    scene.value = 'Night'
    scene.onchange()
    check(panel.style.getPropertyValue('--ink')==='white' && snow!==panel.style.getPropertyValue('--surface'),'night theme')
    alpha.value = 100
    alpha.oninput()
    check(getComputedStyle(surface).opacity==='1' && get('#frost').hidden,'opaque adaptive surface')
    check(JSON.parse(localStorage.getItem('waves.appearance.v1')).smooth===false,'stored effects')
    dark.click()
    check(get('#glass-options').hidden,'hide density')
    gear.click()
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
    const firstLyric = get('#lyrics p[aria-current]')
    function checkEmphasis(active, other) {
      const current = getComputedStyle(active), inactive = getComputedStyle(other)
      check(current.backgroundColor==='rgba(0, 0, 0, 0)' && current.color===inactive.color,'text-only lyric highlight')
      check(current.fontWeight==='700' && inactive.fontWeight==='400' &&
        current.opacity==='1' && Number(inactive.opacity)<1,'active lyric emphasis')
      check(current.paddingInlineStart===inactive.paddingInlineStart,'aligned lyric text')
    }
    checkEmphasis(firstLyric, firstLyric.nextElementSibling)
    const [lineMode, wordMode] = get('#lyric-style div').children
    wordMode.click()
    const fill = n => parseFloat(firstLyric.children[n].style.getPropertyValue('--fill'))
    check(firstLyric.textContent==='The tide rolls in' && fill(0)===100 && fill(2)===0,'word cues')
    get('#smooth').click()
    if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
      get('input').value = 13000
      get('input').dispatchEvent(new Event('input'))
      check(fill(1)>0 && fill(1)<100,'partial fill while scrubbing')
      get('input').value = 12500
      get('input').dispatchEvent(new Event('input'))
      get('input').onchange()
      check(fill(1)<5,'rewind word fill')
    }
    get('#smooth').click()
    lineMode.click()
    check(!firstLyric.children.length && firstLyric.textContent==='The tide rolls in','classic text restored')
    get('#play').click()
    check(playing,'play')
    get('#play').click()
    check(!playing,'pause')
    const seek = get('input')
    seek.value = 30000
    seek.oninput()
    seek.onchange()
    check(ms===30000 && currentLine()==='From the last train home','seek')
    checkEmphasis(get('#lyrics p[aria-current]'), firstLyric)
    function currentLine() { return get('p[aria-current]').textContent }
    const openSave = () => get('#save').click()
    const liked = get('[value=liked]'), raid = get('[value=raid]')
    const compactHeight = get('main').offsetHeight
    openSave()
    check(get('main').offsetHeight > compactHeight && !get('#library').hidden,'inline expansion')
    get('#play').click()
    check(playing && !get('#library').hidden,'play while choosing playlists')
    get('#play').click()
    openSave()
    check(get('main').offsetHeight === compactHeight,'toggle closed')
    openSave()
    liked.click()
    raid.click()
    get('[value=done]').click()
    check(get('#save').classList.contains('saved'),'saved indicator')
    openSave()
    liked.click()
    get('[value=cancel]').click()
    openSave()
    check(liked.checked && raid.checked,'cancel preserves both selections')
    get('#next').click()
    check(get('#library').hidden && !liked.checked && !raid.checked,'isolated track selections')
    get('#prev').click()
    openSave()
    check(liked.checked && raid.checked,'saved on return')
    liked.click()
    raid.click()
    get('[value=done]').click()
    check(!get('#save').classList.contains('saved'),'remove from all')
    get('#next').click()
    check(get('h1').textContent==='Afterglow' && ms===0,'next')
    wordMode.click()
    seek.value = 13000
    seek.dispatchEvent(new Event('input'))
    seek.onchange()
    check(get('#lyric-style small').textContent==='Estimated timing' &&
      get('#lyrics p[aria-current]').children.length===4,'estimated word timing')
    check(panel.dataset.theme==='dark','track change preserves theme')
    gear.click()
    album.click()
    gear.click()
    receive({type:'lyrics_updated',payload:{trackId:'t1',lines:[]}})
    check(get('p').textContent==='Gold on the rooftops','stale lyrics')
    get('#next').click()
    check(get('#lyrics').textContent.includes('No synced'),'missing lyrics')
    check(get('#lyric-style').hidden,'no word controls without lyrics')
    lineMode.click()
    const lyricsStyle = getComputedStyle(get('#lyrics'))
    check(lyricsStyle.scrollbarWidth==='none' && lyricsStyle.overflowY==='auto','scrollable lyrics without a scrollbar')
    get('#prev').click()
    check(index===1,'previous')
    get('#shuffle').click()
    get('#repeat').click()
    get('#repeat').click()
    check(shuffle && repeat===2,'modes')
    get('#expand').click()
    check(get('#lyrics').hidden,'collapse')
    const [now,all,music,podcasts,books] = get('#categories').children
    const catalog = get('#catalog')
    get('#play').click()
    const before = ms
    all.click()
    check(catalog.children.length===8 && playing && get('#player').hidden,'browse all')
    music.click()
    check(catalog.children.length===4,'music')
    podcasts.click()
    check(catalog.children.length===2 && catalog.textContent.includes('Field Notes'),'podcasts')
    now.click()
    check(playing && ms===before && index===1 && catalog.hidden,'return without resetting')
    books.click()
    check(catalog.children.length===2,'audiobooks')
    catalog.firstChild.click()
    check(!get('#player').hidden && get('h1').textContent==='The Glass Sea' && playing,'select book')
    get('#prev').click()
    check(index===1,'previous after browsing')
    music.click()
    const search = get('#search-toggle'), field = get('#query'), list = get('#results')
    function type(value) {
      field.value = value
      field.dispatchEvent(new Event('input'))
    }
    function key(value) {
      field.dispatchEvent(new KeyboardEvent('keydown',{key:value,bubbles:true}))
    }
    search.click()
    check(document.activeElement===field && catalog.hidden,'search focus')
    type('  NORTH pier ')
    check(list.children.length===3,'artist matches')
    type('missing song')
    check(!list.children.length && get('#search-status').textContent.includes('No matches'),'empty results')
    key('Escape')
    check(!catalog.hidden && catalog.children.length===4 && playing && index===1,'escape restores music')
    search.click()
    type('crossings')
    check(list.children.length===1,'album match')
    key('Enter')
    check(index===2 && playing && !get('#player').hidden,'enter plays result')
    search.click()
    type('tides')
    list.firstElementChild.click()
    check(index===0 && playing,'title selection')
    search.click()
    check(list.children.length===2 && list.firstChild.textContent.includes('Tides'),'recent selections')
    list.firstElementChild.click()
    search.click()
    check(list.children.length===2,'deduplicate recents')
    get('#close-search').click()
    check(!get('#player').hidden && search.getAttribute('aria-expanded')==='false','close search')
    document.title='PASS'
  } catch (e) { document.title='FAIL '+e.message }
}
// Windows replaces preview.js and reuses the same rows when Spotify revises times.
function hostTest() {
  const get = s => document.querySelector(s)
  function check(ok,message) { if (!ok) throw Error(message) }
  try {
    const sample = document.createElement('canvas')
    sample.id = 'scenery'
    document.body.append(sample)
    const receive = makePlayer(() => {}, () => [30,40,50])
    const send = (type, data) => receive({type,payload:{trackId:'t1',...data}})
    const tick = positionMs => send('timeline_tick',{positionMs,playing:false})
    send('track_updated',{title:'Tides',artist:'North Pier',album:'Shore',durationMs:210000,artworkUrl:null})
    get('#expand').click()
    const lines = [{startMs:12000,text:'The tide  rolls in'},{startMs:210000,text:'Again'}]
    send('lyrics_updated',{lines})
    tick(12500)
    const row = get('#lyrics p')
    check(get('#lyric-style').offsetHeight && get('#lyric-style small').textContent==='Estimated timing','Windows toggle')
    check(row.children.length===4 && row.textContent===lines[0].text,'live words preserve whitespace')
    const fill = i => parseFloat(row.children[i].style.getPropertyValue('--fill'))
    check(fill(3)===0,'future word')
    lines[1].startMs = 12550
    tick(12500)
    check(fill(3)===100,'revised timing without replacing rows')
    tick(12600)
    check(!row.children.length && get('#lyrics p[aria-current]').textContent==='Again','next line')
    tick(12000)
    check(fill(3)===0,'rewound')
    get('#lyric-style button').click()
    check(!row.children.length && row.textContent===lines[0].text,'classic mode')
    document.documentElement.dataset.layout = 'banner'
    check(!get('#lyric-style').offsetHeight,'hidden on banner')
    delete document.documentElement.dataset.layout
    get('#lyric-style button:last-of-type').click()
    send('lyrics_updated',{lines:[{startMs:20000,endMs:23000,text:'Hold this note',partsEstimated:false,
      parts:[{startMs:20000,text:'Hold '},{startMs:20200,text:'this '},{startMs:20400,text:'note'}]},{startMs:30000,text:'Next'}]})
    tick(20500)
    const held = get('#lyrics p[aria-current]')
    const heldFill = i => parseFloat(held.children[i].style.getPropertyValue('--fill'))
    check(get('#lyric-style small').textContent==='Word timing' && heldFill(1)===100 &&
      heldFill(2)>0 && heldFill(2)<100,'word timing from the host')
    tick(20700)
    check(heldFill(2)===100,'a sung word is lit through its held note')
    document.title='PASS'
  } catch (e) { document.title='FAIL '+e.message }
}
const dir = fs.mkdtempSync(path.join(__dirname,'check-'))
try {
  const html = fs.readFileSync(path.join(__dirname,'index.html'),'utf8')
  const file = path.join(dir,'test.html')
  for (const test of [browserTest, hostTest]) {
    const page = test === hostTest ? html.replace('<script src="preview.js"></script>','') : html
    fs.writeFileSync(file,page.replace('<html lang="en">','<html lang="en"><base href="../">')
      .replace('</html>','<script>window.onload='+test.toString()+'</script></html>'))
    const output = execFileSync(process.env.EDGE || 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
      ['--headless','--no-first-run','--user-data-dir='+path.join(dir,test.name),'--dump-dom',pathToFileURL(file).href],
      {encoding:'utf8',timeout:20000,stdio:['ignore','pipe','ignore']})
    assert.equal(output.match(/<title>(.*?)<\/title>/)?.[1],'PASS')
  }
  console.log('Player checks passed')
} finally {
  fs.rmSync(dir,{recursive:true,force:true,maxRetries:5})
}
