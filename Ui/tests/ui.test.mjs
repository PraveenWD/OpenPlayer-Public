import {test, before,after} from 'node:test'
import assert from 'node:assert/strict'
import {chromium} from 'playwright-core'
import {existsSync} from 'node:fs'
import {mkdir,readFile} from 'node:fs/promises'
import {join} from 'node:path'
import {fileURLToPath} from 'node:url'

const build=fileURLToPath(new URL('../build/',import.meta.url))
const exe=[process.env.CHROMIUM,
  'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe',
  'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
  '/usr/bin/chromium','/usr/bin/google-chrome','/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
].find(name=>name&&existsSync(name))
const evidence=process.env.OPEN_PLAYER_CAPTURE
let browser,posterJpeg
const originUrl='https://appassets.androidplatform.net/'
before(async()=>{
  assert.ok(exe,'Set CHROMIUM to an installed Chromium executable')
  if(evidence)await mkdir(evidence,{recursive:true})
  browser=await chromium.launch({executablePath:exe,headless:true,args:['--disable-background-networking','--disable-component-update','--disable-default-apps','--no-first-run']})
  // Create the default poster in memory once. No sample files are needed.
  const page=await browser.newPage()
  try{
    const data=await page.evaluate(()=>{
      const canvas=document.createElement('canvas')
      // A solid black picture is indistinguishable from a missing preview.
      canvas.width=160
      canvas.height=100
      const ctx=canvas.getContext('2d'),sky=ctx.createLinearGradient(0,0,0,100)
      sky.addColorStop(0,'#183954')
      sky.addColorStop(.7,'#da7851')
      sky.addColorStop(1,'#f8b474')
      ctx.fillStyle=sky
      ctx.fillRect(0,0,160,100)
      ctx.fillStyle='#ffe4ae'
      ctx.beginPath();ctx.arc(88,58,17,0,2*Math.PI);ctx.fill()
      for(const [color,top] of [['#294158',57],['#101e32',70]]){
        ctx.fillStyle=color
        ctx.beginPath();ctx.moveTo(0,100);ctx.lineTo(0,top)
        ctx.bezierCurveTo(64,top-14,70,top+56,160,top-12)
        ctx.lineTo(160,100);ctx.fill()
      }
      return canvas.toDataURL('image/jpeg')
    })
    assert.match(data,/^data:image\/jpeg;base64,/)
    posterJpeg=Buffer.from(data.split(',')[1],'base64')
  }finally{await page.close()}
})
after(async()=>{await browser?.close()})
const titles=['Last Tide','The Rain','Night Train','Detour','Over the Hills','On the Horizon','Deep Water','Three Days','One Summer','The Eight','Silence','Wind']
const items=[...titles,...Array(7).fill(titles[0])].map((title,i)=>{
  const n=i===0?1:i>=titles.length?i-titles.length+2:null
  return {title,id:i+1,season:n==null?null:n>5?2:1,episode:n==null?null:n>5?n-5:n,
    position:i===0?327000:i===3?42000:0,duration:1467000,finished:false}
})
const rows=titles.map((_,i)=>({entries:i===0?[0,12,13,14,15,16,17,18]:[i],current:i}))
const shelves=[{title:'Continue Watching',rows:[0,3]},{title:'Recently Added',rows:titles.map((_,i)=>i)}]
function host(tv,phone){
  return {streamProxy:{ready:true},device:{platform:phone||tv?'android':'windows',tv,torrent:true,scene:!phone,inspect:true,pick:true,folder:true,scan:true,version:'2.0.0',
    pip:true,share:phone,fullscreen:!phone&&!tv,stereo:!phone,audioDelay:true,brightness:phone,moments:true,snapshot:true},
    library:{items,rows,shelves},settings:[{name:'Controls',settings:[
      {key:'home',label:'Home layout',index:0,values:['Classic','Full bleed']},
      {key:'layout',label:'Player style',index:1,values:['Glass','Cinema']},
      {key:'previews',label:'Autoplay previews',index:1,values:['Off','On']},
      {key:'previewSound',label:'Preview sound',index:1,values:['Off','On']},
      {key:'autonext',label:'Play next episode',index:1,values:['Off','On']},
      {key:'low',label:'Low memory mode',index:0,values:['Off','On']},
      {key:'hold',label:'Hold for 2×',index:1,values:['Off','On']},
      {key:'online',label:'Online title details',index:0,values:['Off','On']}
    ]}]}
}
function streams(){
  const audio=['Tamil 5.1 (640kbps)','Telugu 5.1 (640kbps)','Hindi 5.1 (640kbps)','English 5.1 (192kbps)']
    .map((name,i)=>({id:i+1,name,language:name.split(' ')[0]}))
  const subtitles=[{id:1,name:'English [CC]',language:'English',cc:true},{id:-2,name:'Tamil',language:'Tamil',file:true}]
  return {id:1,width:3840,height:2160,duration:1467000,audio,subtitles,selected:{audio:4,subtitles:1}}
}
function video(){
  return {id:1,sample:false,time:327000,duration:1467000,volume:75,boost:false,rate:1,delay:0,audio_delay:0,seekable:true,
   chapters:[[0,"Opening"],[240000,"மாலை"]],fps:120,width:1920,height:1080,lost:0,state:'playing',info:[['Display','120 Hz']],
   audio:[{id:1,name:'Tamil',selected:true},{id:2,name:'English',selected:false}],
   subtitles:[{id:-1,name:'Off',selected:false},{id:3,name:'Sinhala',selected:true}]}
}
async function launch(t,width=1280,height=720,tv=false,phone=false,initial=host(tv,phone),compat=false,withoutArt=false,dpr=1){
  const context=await browser.newContext({viewport:{width,height},deviceScaleFactor:dpr,hasTouch:phone,isMobile:phone})
  const page=await context.newPage()
  page.setDefaultTimeout(5500)
  const issues=[]
  page.on('pageerror',err=>issues.push(String(err)))
  t.after(async()=>{await context.close();assert.deepEqual(issues,[])})
  // Every resource, including the synthetic origin below, is served in memory.
  await context.route('**/*',async route=>{
    const url=route.request().url()
    const path=url.slice(originUrl.length)
    if(withoutArt&&path.startsWith('art/'))return route.fulfill({status:404,body:''})
    if(path.startsWith('art/')&&path.endsWith('/logo'))return route.fulfill({status:404,body:''})
    const art=path.startsWith('art/')||path.startsWith('matched/')||/^review\/[1-9]\d*$/.test(path)
    if(!url.startsWith(originUrl)||(!art&&!['index.html','app.css','app.js','licences.js','focus.js','open-player.png'].includes(path))){
      issues.push('Unbundled request');return route.abort()
    }
    if(art){
      const picture=process.env.OPEN_PLAYER_ART_TESTS
      const alt=picture&&join(picture,'art-'+path.split('/')[1]+'.jpg')
      return route.fulfill({contentType:'image/jpeg',body:alt&&existsSync(alt)?await readFile(alt):posterJpeg})
    }
    const file=compat&&['app.css','app.js','focus.js'].includes(path)?'compat/'+path:path
    const type={'focus.js':'text/javascript','licences.js':'text/javascript','app.js':'text/javascript','app.css':'text/css','open-player.png':'image/png','index.html':'text/html'}[path]
    return route.fulfill({contentType:type,body:await readFile(join(build,file))})
  })
  await page.addInitScript(data=>{
    // The suite emulates the fast and constrained hardware tiers explicitly.
    Object.defineProperty(navigator,'hardwareConcurrency',{value:8,configurable:true})
    window.commands=[]
    // Record the connection cue as timing and gain data, without audio output.
    window.tones=[]
    window.AudioContext=class {
      state='running'
      currentTime=0
      resume(){return Promise.resolve()}
      close(){this.state='closed';return Promise.resolve()}
      createOscillator(){
        const entry={}
        return {frequency:{},connect(node){entry.envelope=node.gain},
          start(at){window.tones.push(entry);entry.time=at;entry.hz=this.frequency.value},
          stop(at){entry.end=at}}
      }
      createGain(){return {connect(){},gain:{setValueAtTime(){},exponentialRampToValueAtTime(){},
        linearRampToValueAtTime(value){this.peak=value}}}}
    }
    window.OpenPlayer={postMessage(raw){
       const cmd=JSON.parse(raw)
       window.commands.push(cmd)
       if(cmd.action==='ready')window.playerEvent(data)
       if(cmd.action==='setting'){
         for(const g of data.settings)for(const x of g.settings)if(x.key===cmd.key){
           if(cmd.key==='accent'&&cmd.index){x.index=1;x.values[1]='#'+(cmd.index-1).toString(16).padStart(6,'0').toUpperCase()}
           else x.index=cmd.index
         }
         window.playerEvent({settings:structuredClone(data.settings)})
       }
    }}
  },initial)
  await page.goto(originUrl+'index.html')
  await page.locator('.navbar').waitFor()
  assert.equal(await page.locator('body').innerText().then(s=>s.toLowerCase().includes('profile')),false)
  return page
}
async function shot(page,name,ms=520){
  if(!evidence)return
  await page.waitForFunction(()=>[...document.querySelectorAll('img')].every(img=>img.getBoundingClientRect().top>=innerHeight||img.getBoundingClientRect().left>=innerWidth||img.complete))
  await page.waitForTimeout(ms)
  await page.screenshot({path:join(evidence,name+'.png')})
}
async function patch(page,data){await page.evaluate(d=>window.playerEvent(d),data)}
async function sent(page,action){
  return page.evaluate(a=>window.commands.filter(c=>c.action===a),action)
}
const approximate=(v,target)=>assert.ok(Math.abs(v-target)<2.8,v+' should be close to '+target)
test('Stream inspects before connecting and keeps unplayed sources out of history',async t=>{
  for(const [w,h,tv,phone] of [[1280,720,false,false],[1280,720,true,false],[390,844,false,true]]){
    const page=await launch(t,w,h,tv,phone)
    const button=name=>page.getByRole('button',{name,exact:true})
    if(!phone)for(const width of tv?[960,1280,1920]:[760,850,940,1024,1280]){
      await page.setViewportSize({width,height:h})
      const strip=await page.locator('.navbar .top-tabs').evaluate(row=>{
        const css=getComputedStyle(row)
        return [css.backgroundColor,css.boxShadow]
      })
      assert.deepEqual(strip,['rgba(0, 0, 0, 0)','none'])
      const overlap=await page.locator('.navbar').evaluate(bar=>{
        const tabs=bar.querySelector('.top-tabs').getBoundingClientRect()
        const tools=bar.querySelector('.trailing').getBoundingClientRect()
        return tabs.width>0&&tabs.right>tools.left
      })
      assert.ok(!overlap,'Overlapping navigation at '+width)
    }
    await button('Stream').click()
    await page.getByLabel('Magnet link').waitFor()
    assert.deepEqual(await sent(page,'torrentPlay'),[])
    await button('Torrent file').click()
    assert.deepEqual(await sent(page,'torrentPick'),[{action:'torrentPick'}])
    await patch(page,{torrent:{token:12,files:[{id:1,title:'Sea',bytes:8000000},{id:2,title:'Coast',bytes:203414000}]}})
    assert.deepEqual(await sent(page,'torrentPlay'),[])
    await button('Play Coast').click()
    assert.deepEqual(await sent(page,'torrentPlay'),[{action:'torrentPlay',id:2,token:12}])
    if(phone)await page.setViewportSize({width:h,height:w})
    const sample={...video(),id:2147483647,sharedTitle:'Coast',torrent:true,state:'loading'}
    await patch(page,{torrent:null,video:sample})
    await page.getByText('Opening stream…').waitFor()
    await patch(page,{video:{...sample,openingMessage:'Finding peers…'}})
    await page.getByText('Finding peers…').waitFor()
    assert.equal(await page.locator('.player .transport, .player input').count(),0)
    assert.equal(await page.locator('.player button').count(),1)
    assert.equal(await page.locator('.stream-opening img').count(),0)
    assert.deepEqual(await page.locator('.stream-opening').evaluate(el=>[getComputedStyle(el).backgroundColor,getComputedStyle(el).backgroundImage]),['rgb(0, 0, 0)','none'])
    await shot(page,'stream-opening-'+(tv?'tv':phone?'mobile':'desktop'),200)
    assert.equal(await button('Close video').isVisible(),true)
    assert.equal(await page.locator('.transport-center:visible').count(),0)
    await page.keyboard.press('Space')
    assert.deepEqual(await sent(page,'pause'),[])
    await patch(page,{video:{...sample,state:'playing'}})
    assert.equal(await button('Moments').count(),0)
    await button('Forward 10 seconds').click()
    assert.deepEqual(await sent(page,'seekBy'),[{action:'seekBy',id:2147483647,value:10000}])
    await button('Close video').click()
    await patch(page,{video:null})
    await button('Stream').click()
    await button('Close Stream').click()
    assert.ok((await sent(page,'torrentClear')).length>0)
    assert.equal((await sent(page,'play')).length,0)
  }
})
test('Watch Party grants only transport to a paired device and revokes it while playing',async t=>{
  const screen=await launch(t,1280,720,true,false)
  const party={role:'host',room:'D01A7C',title:'Test',members:2,devices:[{id:1,allowed:false},{id:2,allowed:false}]}
  await patch(screen,{party,video:video()})
  await screen.getByRole('button',{name:'Share controls · Device 2',exact:true}).click()
  await patch(screen,{party:{...party,devices:[party.devices[0],{id:2,allowed:true}]}})
  await screen.getByRole('button',{name:'Stop sharing controls · Device 2'}).click()
  assert.deepEqual(await sent(screen,'shareControl'),[true,false].map(allowed=>({action:'shareControl',room:'D01A7C',device:2,allowed})))
  for(const phone of [true,false]){
    const page=await launch(t,phone?800:1280,phone?360:720,false,phone)
    const button=name=>page.getByRole('button',{name,exact:true})
    const guest={role:'guest',deviceId:2,title:'Test',canControl:false}
    const media={...video(),id:2147483647,sharedTitle:'Test'}
    await patch(page,{party:guest,video:media})
    assert.ok(await page.locator('button[aria-label="Forward 10 seconds"]').isDisabled())
    await button('Pause').click()
    await page.getByText('This device · Device 2').waitFor()
    await button('Close Watch Party').click()
    await patch(page,{party:{...guest,canControl:true}})
    await button('Forward 10 seconds').click()
    await button('Pause').click()
    assert.deepEqual(await sent(page,'partyControl'),[
      {action:'partyControl',device:2,operation:'seekBy',value:10000},
      {action:'partyControl',device:2,operation:'pause',value:1}])
    for(const kind of ['seekBy','pause','play','newCode'])assert.deepEqual(await sent(page,kind),[])
    await patch(page,{party:guest})
    assert.ok(await page.locator('button[aria-label="Forward 10 seconds"]').isDisabled())
    assert.equal(await button('Moments').count(),0)
  }
})
test('Watch Party discovers local rooms, accepts a code only and clears it on submit',async t=>{
  const page=await launch(t)
  await patch(page,{party:{role:'off'}})
  assert.equal((await sent(page,'discover')).length,0)
  await page.locator('.navbar [aria-label=Share]').click()
  await page.getByRole('button',{name:'Watch Party',exact:true}).click()
  await page.getByRole('dialog',{name:'Watch Party'}).waitFor()
  assert.equal((await sent(page,'discover')).length,1)
  await patch(page,{nearby:{rooms:[]}})
  await page.getByText(/No hosts found/).waitFor()
  await page.getByRole('button',{name:'Refresh'}).click()
  assert.equal((await sent(page,'discover')).length,2)
  await patch(page,{nearby:{rooms:['F0A9CD','8D20CE']}})
  assert.equal(await page.locator('#session-pin').count(),0)
  await page.getByRole('button',{name:'Open Player · 8D20CE'}).click()
  const field=page.getByLabel('Pairing code')
  await field.fill('a08-12')
  assert.equal(await field.inputValue(),'0812')
  assert.equal(await page.getByRole('button',{name:'Join',exact:true}).isDisabled(),true)
  await page.getByRole('button',{name:'Open Player · F0A9CD'}).click()
  assert.equal(await field.inputValue(),'')
  await field.fill('0182 3495')
  await shot(page,'ui-room-join')
  await field.press('Enter')
  assert.deepEqual(await sent(page,'join'),[{action:'join',room:'F0A9CD',code:'01823495'}])
  assert.equal(await field.inputValue(),'')
  assert.equal((await sent(page,'play')).length,0)
  await patch(page,{party:{role:'off',connecting:true}})
  await page.getByText('Cancel',{exact:true}).waitFor()
  await page.keyboard.press('Escape')
  assert.equal((await sent(page,'leave')).length,1)
})
test('a single host is selected on a phone, and a used code disappears on TV',async t=>{
  const phone=await launch(t,390,844,false,true)
  await patch(phone,{party:{role:'off'}})
  await phone.locator('.browse-page [aria-label=Share]').click()
  await phone.getByText('Watch Party',{exact:true}).click()
  await patch(phone,{nearby:{rooms:['D01A7C']}})
  await phone.getByLabel('Pairing code').fill('04571103')
  await shot(phone,'ui-room-phone')
  await phone.getByRole('button',{name:'Join',exact:true}).click()
  assert.equal((await sent(phone,'join'))[0].room,'D01A7C')
  const tv=await launch(t,1920,1080,true)
  const party={role:'host',room:'D01A7C',code:'04571103',title:items[0].title,members:0}
  await patch(tv,{party,video:video()})
  await tv.getByLabel('Pairing code').waitFor()
  assert.equal((await tv.getByLabel('Pairing code').textContent()).replaceAll(' ',''),'04571103')
  await shot(tv,'ui-room-host')
  await patch(tv,{party:{...party,code:null,members:1}})
  await tv.getByText(/1 guest connected/).waitFor()
  assert.equal(await tv.getByLabel('Pairing code').count(),0)
  await tv.getByRole('button',{name:'New pairing code'}).click()
  assert.equal((await sent(tv,'newCode')).length,1)
  await tv.getByRole('button',{name:'Stop sharing'}).click()
  assert.equal((await sent(tv,'leave')).length,1)
})
test('removal needs a separate confirmation and defaults to Cancel on every layout',async t=>{
  for (const [width,height,tv,phone] of [[360,640,false,true],[1280,720,true,false],[1024,600,false,false]]){
    const page=await launch(t,width,height,tv,phone)
    await page.getByRole('button',{name:'Details for Last Tide'}).first().click()
    const ask=async ()=>{
      await openTitleOptions(page)
      await page.getByRole('button',{name:'Remove from library',exact:true}).click()
      await page.getByRole('dialog',{name:'Remove from library?'}).waitFor()
      await page.waitForFunction(()=>document.activeElement?.textContent==='Cancel')
    }
    await ask()
    assert.match(await page.locator('#remove-item').innerText(),/Last Tide/i)
    await shot(page,'remove-'+(tv?'tv':phone?'mobile':'desktop'),220)
    await page.keyboard.press('Enter')
    await page.locator('.prompt').waitFor({state:'detached'})
    assert.equal((await sent(page,'forget')).length,0)
    await ask()
    await page.keyboard.press('Escape')
    assert.equal((await sent(page,'forget')).length,0)
    await ask()
    const yes=page.getByRole('button',{name:'Remove',exact:true})
    const no=page.getByRole('button',{name:'Cancel',exact:true})
    // Fractional translations during entry can round a 48px target down
    // to 47.99997px. Measure both buttons in the same settled layout.
    await page.locator('.prompt').evaluate(el=>Promise.all(el.getAnimations().map(a=>a.finished)))
    const a=await yes.boundingBox(),b=await no.boundingBox()
    assert.ok(a.height>=48 && b.height>=48)
    assert.ok(phone?b.y>a.y:b.x>a.x)
    assert.equal(await yes.evaluate(el=>getComputedStyle(el).backgroundColor),'rgb(229, 9, 20)')
    await yes.click()
    assert.deepEqual(await sent(page,'forget'),[{action:'forget',id:1}])
    await patch(page,{notice:'Removed from library. The file is still on your device.'})
    await page.locator('.notice[role=status]').waitFor()
    assert.match(await page.getByRole('status').first().innerText(),/still on your device/)
  }
})
test('saved stream removal matches the theme and keeps focus inside the confirmation',async t=>{
  for(const [tv,phone] of [[true,false],[false,true],[false,false]]){
    const state=structuredClone(host(tv,phone))
    Object.assign(state.library.items[3],{stream:true,streamed:true})
    state.settings[0].settings.push(
      {key:'theme',index:0,values:[phone?'Light':'OLED black']},
      {key:'corners',index:0,values:['Rounded']},
      {key:'accent',index:0,values:['#F87828']})
    const page=await launch(t,phone?320:1280,phone?568:720,tv,phone,state)
    const body=posterJpeg.toString('base64')
    await patch(page,{streamArt:{id:4,mime:'image/jpeg',body}})
    await page.locator('.scroller [data-poster="4"] .poster-face').first().click()
    await openTitleOptions(page)
    await page.getByRole('button',{name:'Remove from library',exact:true}).click()
    const prompt=page.getByRole('dialog',{name:'Remove from library?'})
    await prompt.locator('.stream-still.loaded').waitFor()
    assert.equal(await prompt.locator('#remove-item').textContent(),'Detour')
    assert.match(await prompt.locator('#remove-note').innerText(),/saved stream/i)
    const yes=prompt.getByRole('button',{name:'Remove',exact:true})
    assert.equal(await yes.evaluate(el=>getComputedStyle(el).backgroundColor),'rgb(248, 120, 40)')
    assert.ok(await prompt.evaluate(el=>el.scrollWidth<=el.clientWidth))
    assert.equal(await page.evaluate(()=>document.activeElement.textContent),'Cancel')
    await page.keyboard.press(tv?'ArrowLeft':'Tab')
    assert.equal(await page.evaluate(()=>document.activeElement.textContent),'Remove')
    await page.keyboard.press(tv?'ArrowRight':'Shift+Tab')
    assert.equal(await page.evaluate(()=>document.activeElement.textContent),'Cancel')
    await shot(page,'remove-stream-'+(phone?'mobile':tv?'tv':'desktop'),260)
    await page.keyboard.press('Enter')
    await prompt.waitFor({state:'detached'})
    assert.deepEqual(await page.evaluate(()=>window.commands.filter(c=>/^(forget|play|preview|torrent|streamLink|magnetOnce)/i.test(c.action))),[])
  }
})

test('portrait poster, title sheet, seasons and privacy when offline',async t=>{
  const page=await launch(t,390,844,false,true)
  const hero=page.locator('.hero')
  const card=await page.locator('.poster-face').first().boundingBox()
  approximate(card.height,card.width*1.4)
  assert.equal(await hero.locator('.cta').count(),2)
  assert.ok(await page.locator('.home-filters').isVisible())
  await shot(page,'ui-portrait')
  await page.getByRole('button',{name:'Details for Last Tide'}).tap()
  await page.locator('.detail').waitFor()
  assert.equal(await page.locator('.facts').count(),0)
  assert.equal(await page.locator('.series-art, .episode-header h2').count(),0)
  assert.equal(await page.locator('.episode').count(),5)
  assert.equal(await page.locator('.seasons button').count(),2)
  await shot(page,'ui-mobile-offline')
  await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'online',index:1})))
  await patch(page,{facts:{id:1,detail:{description:'A keeper returns to an island before the last ferry leaves.',cast:'Test performer',genres:'Drama',rating:'7.5',year:'2025',episodes:[]}}})
  await page.locator('.facts').waitFor()
  assert.match(await page.locator('.facts').innerText(),/IMDb.*7\.5/)
  await patch(page,{facts:{id:1,detail:null}})
  await page.locator('.facts').waitFor({state:'detached'})
  await page.getByText('Season 2',{exact:true}).tap()
  assert.equal(await page.locator('.episode').count(),3)
  await page.locator('.episode').first().tap()
  assert.equal((await sent(page,'play')).at(-1).id,17)
})
test('TV deck dimensions, directional focus and episode entry',async t=>{
  const page=await launch(t,1280,720,true)
  await shot(page,'ui-tv')
  await page.keyboard.press('ArrowDown')
  await page.locator('[data-deck]').waitFor()
  await page.waitForTimeout(720)
  const box=await page.locator('[data-deck]').boundingBox()
  approximate(box.x,1280*.033);approximate(box.y,720*.182)
  approximate(box.width,1280*.469);approximate(box.height,720*.469)
  await page.keyboard.press('ArrowDown')
  await page.waitForTimeout(700)
  assert.equal(await page.locator('.deck-page>h2').innerText(),'Recently Added')
  await shot(page,'ui-shelves')
  await page.keyboard.press('ArrowRight')
  assert.equal(await page.locator('.deck-focus h1').textContent(),'The Rain')
  await page.keyboard.press('ArrowLeft')
  await page.locator('[data-deck]:focus').waitFor()
  await page.keyboard.press('Enter')
  await page.locator('.episodes').waitFor()
  await shot(page,'ui-episodes')
})
test('TV and laptop keep the entire episode rail above local character art while offline',async t=>{
  for(const [width,height,tv] of [[1366,768,false],[1920,1080,true],[900,520,false],[720,420,true]]){
    const page=await launch(t,width,height,tv)
    await page.getByRole('button',{name:'More Info',exact:true}).click()
    await page.locator('.series-art[data-ready=true] .character.loaded').waitFor()
    await page.waitForTimeout(380)
    assert.equal(await page.locator('.episode-header h2').textContent(),'Episodes')
    const layers=await page.evaluate(()=>{
      const hero=document.querySelector('.series-art')
      const rail=document.querySelector('.episodes')
      const cards=[...rail.querySelectorAll('.episode-frame')].map(v=>v.getBoundingClientRect())
        .filter(b=>b.left>0&&b.right<=innerWidth)
      return {above:+getComputedStyle(rail).zIndex>+getComputedStyle(hero).zIndex,
        inert:getComputedStyle(hero).pointerEvents==='none',visible:cards.length,
        reachable:cards.every(r=>r.bottom<=innerHeight&&document.elementFromPoint(r.left+r.width/2,r.top+r.height/2)?.closest('.episode')),
        width:document.documentElement.scrollWidth}
    })
    assert.ok(layers.above&&layers.inert&&layers.visible>=3&&layers.reachable&&layers.width<=width,JSON.stringify({width,layers}))
    await page.locator('[data-detail-play]').focus()
    await page.keyboard.press('ArrowDown')
    assert.equal(await page.locator(':focus').textContent(),'Season 1')
    await page.keyboard.press('ArrowDown')
    assert.equal(await page.locator(':focus').getAttribute('data-episode'),'1')
    for(let i=0;i<4;i++)await page.keyboard.press('ArrowRight')
    await page.waitForTimeout(590)
    assert.equal(await page.locator(':focus').getAttribute('data-episode'),'16')
    const last=await page.locator('.episode:focus .episode-frame').boundingBox()
    assert.ok(last.x+last.width<=width+1,'Focused episode must be completely visible')
    await page.keyboard.press('Enter')
    assert.equal((await sent(page,'play')).at(-1).id,16)
    await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'online',index:1})))
    const details={description:'Only while connected',year:'2025',rating:'8.7',genres:'Drama',cast:'Example performer',
      episodes:[{season:1,number:1,title:'A local test',summary:'Episode synopsis',date:'2025'}]}
    await patch(page,{facts:{id:1,detail:details}})
    await page.locator('.facts .cast').waitFor()
    await patch(page,{facts:null})
    await page.locator('.facts').waitFor({state:'detached'})
    assert.doesNotMatch(await page.locator('.detail').innerText(),/performer|IMDb|Only while|Episode synopsis|A local test/)
    assert.ok(await page.locator('.series-art .character.loaded').isVisible())
    await page.close()
  }
})

test('series scene pin, cross-season selection, reset and unavailable still fallback',async t=>{
  const page=await launch(t)
  await patch(page,{video:video()})
  await page.getByRole('button',{name:'Playback info',exact:true}).click()
  await page.getByRole('button',{name:'Controls',exact:true}).click()
  await page.getByRole('button',{name:'Use this scene as series artwork',exact:true}).click()
  assert.deepEqual((await sent(page,'scene')).at(-1),{action:'scene',id:1,position:327000})
  await patch(page,{video:null,library:{items,rows,shelves,scenes:{17:0}}})
  await page.getByRole('button',{name:'More Info',exact:true}).click()
  await page.locator('.series-art[data-ready=true] img[src="./art/17/scene"]').waitFor()
  await page.getByText('Season 2',{exact:true}).click()
  assert.equal(await page.locator('.episode').count(),3)
  assert.equal(await page.locator('.character').getAttribute('src'),'./art/17/scene')
  await openTitleOptions(page)
  await page.getByText('Restore automatic series artwork').click()
  assert.deepEqual((await sent(page,'scene')).at(-1),{action:'scene',id:1,position:null})
  await patch(page,{library:{items,rows,shelves,scenes:{}}})
  await page.locator('.series-art[data-ready=true] img[src="./art/1/hero"]').waitFor()
  await page.route('**/art/13/scene',route=>route.fulfill({status:404,body:''}))
  await patch(page,{library:{items,rows,shelves,scenes:{13:3000}}})
  await page.waitForTimeout(270)
  await page.locator('.series-art[data-ready=true] img[src="./art/1/hero"]').waitFor()
})

test('open-source notices load only on demand, with no external document',async t=>{
  const page=await launch(t)
  assert.equal(await page.evaluate(()=>performance.getEntriesByType('resource').some(i=>i.name.endsWith('licences.js'))),false)
  await page.locator('.navbar [aria-label=Settings]').click()
  const about=await page.locator('.about').innerText()
  assert.equal(about.split('\n')[0].trim(),'Open Player')
  assert.equal(await page.title(),'Open Player')
  assert.doesNotMatch(about,/\b1\.0\.0\b/)
  await page.getByText('Open-source licences',{exact:true}).click()
  await page.locator('.licence-text').waitFor()
  await page.locator('.licence-nav').getByText('Interface',{exact:true}).click()
  assert.match(await page.locator('.licence-text').textContent(),/Nenad Markus/)
  await page.keyboard.press('Escape')
  await page.locator('[aria-label="Search settings"]').waitFor()
})
test('desktop poster hover, search, settings, playback, hold and tracks',async t=>{
  const page=await launch(t)
  await shot(page,'ui-home')
  const first=page.locator('.scroller .poster').first()
  const neighbor=page.locator('.scroller .poster').nth(1)
  const before=await neighbor.boundingBox()
  const original=await first.boundingBox()
  await first.hover()
  await page.waitForTimeout(500)
  const expanded=await first.boundingBox()
  assert.ok(expanded.width>=1.65*original.width)
  const pushed=await neighbor.boundingBox()
  approximate(pushed.x-expanded.x-expanded.width,before.x-original.x-original.width)
  approximate(pushed.width,before.width)
  approximate(pushed.y,expanded.y)
  approximate(expanded.height,original.height)
  approximate(original.height,original.width*1.4)
  await shot(page,'ui-expanded')
  const scroller=page.locator('.scroller').first()
  async function circle(button){
    const rect=await button.boundingBox()
    const bar=await scroller.boundingBox()
    approximate(rect.width,rect.height)
    assert.ok(rect.width>=44&&rect.width<=60)
    approximate(rect.y+rect.height/2,bar.y+bar.height/2)
    assert.deepEqual(await button.evaluate(el=>{
      const style=getComputedStyle(el)
      return [style.borderRadius,style.color,style.backgroundColor]
    }),['50%','rgb(255, 255, 255)','rgb(32, 32, 32)'])
    return rect.width
  }
  const right=await circle(page.getByRole('button',{name:'More titles',exact:true}).first())
  await page.getByRole('button',{name:'More titles',exact:true}).first().click()
  await page.waitForTimeout(660)
  assert.ok(await scroller.evaluate(el=>el.scrollLeft>el.clientWidth*.3))
  await page.mouse.move(3,3)
  await page.waitForTimeout(250)
  const prev=page.getByRole('button',{name:'Previous titles',exact:true}).first()
  approximate(await circle(prev),right)
  await shot(page,'ui-previous-circle',70)
  await prev.click()
  await page.locator('.navbar [aria-label=Settings]').click()
  await page.locator('[aria-label="Search settings"]').fill('Hold')
  assert.equal(await page.locator('.setting-row').count(),1)
  await page.locator('.setting-row').click()
  assert.equal((await sent(page,'setting')).at(-1).index,0)
  await page.locator('.setting-row').click()
  await page.keyboard.press('Escape')
  await page.keyboard.press('Control+f')
  await page.locator('.query').fill('night')
  assert.equal(await page.locator('.grid .poster').count(),1)
  await page.keyboard.press('Escape')
  await patch(page,{video:video()})
  await page.locator('.player.cinema').waitFor()
  await page.mouse.move(260,250);await page.mouse.down()
  await page.waitForTimeout(500);await page.mouse.up()
  assert.deepEqual((await sent(page,'boost')).map(x=>x.value),[true,false])
  await page.getByRole('button',{name:'Audio & Subtitles',exact:true}).click()
  await page.getByText('English',{exact:true}).click()
  assert.equal((await sent(page,'track')).at(-1).id,2)
  assert.equal(await page.locator('.language-popup [data-kind=subtitles]').isVisible(),true)
  await page.locator('.language-popup [data-kind=subtitles]').getByText('Off',{exact:true}).click()
  assert.equal(await page.locator('.language-popup [data-kind=audio]').isVisible(),true)
  assert.deepEqual((await sent(page,'track')).at(-1),{action:'track',kind:'subtitles',id:-1})
  await page.keyboard.press('Escape')
  await page.getByRole('button',{name:'Playback info',exact:true}).click()
  await page.getByRole('button',{name:'Controls',exact:true}).click()
  await page.getByRole('button',{name:'Chapters',exact:true}).click()
  await page.getByRole('button',{name:/மாலை/}).click()
  assert.equal((await sent(page,'seek')).at(-1).value,240000)
  await page.getByRole('button',{name:'Playback info',exact:true}).click()
  await page.getByRole('button',{name:'Controls',exact:true}).click()
  await page.getByRole('button',{name:'Save video frame',exact:true}).click()
  assert.equal((await sent(page,'snapshot')).length,1)
})
test('Pause fades into the title without a logo. Motion restores controls and resume clears the overlay',async t=>{
  const page=await launch(t)
  const data=host(false,false)
  data.settings[0].settings.push({key:'hide',label:'Hide controls after',values:['2 seconds','Never'],index:0})
  const paused={...video(),state:'paused'}
  await patch(page,{settings:data.settings,video:video()})
  await page.locator('.center-play[aria-label=Pause]').waitFor()
  assert.equal(await page.locator('.player .open-mark').count(),0)
  await patch(page,{video:paused})
  const title=page.locator('.pause-title')
  await page.locator('.center-play[aria-label=Play]').waitFor()
  assert.equal(await title.isVisible(),false)
  await title.waitFor({timeout:5500})
  assert.equal(await title.locator('h1').textContent(),'Last Tide')
  assert.match(await title.innerText(),/Season 1.*Episode 1/)
  assert.equal(await title.getByRole('status').textContent(),'Paused')
  assert.equal(await title.locator('.pause-story').count(),0)
  assert.equal(await page.locator('.player .open-mark').count(),0)
  await shot(page,'ui-pause-title',650)
  await page.mouse.move(220,118)
  await title.waitFor({state:'hidden'})
  await page.getByRole('button',{name:'Moments',exact:true}).click()
  await page.waitForTimeout(2250)
  assert.equal(await title.isVisible(),false)
  await page.keyboard.press('Escape')
  await patch(page,{video:video()})
  await title.waitFor({state:'detached'})
  data.settings[0].settings.at(-1).index=1
  await patch(page,{settings:data.settings,video:paused})
  await page.waitForTimeout(2300)
  assert.equal(await title.isVisible(),false)
  assert.equal(await page.locator('.center-play[aria-label=Play]').isVisible(),true)
})
test('Paused phone and TV use local title data, dismiss on input and respect reduced motion',async t=>{
  for(const phone of [true,false]){
    const page=await launch(t,phone?390:1280,phone?844:720,!phone,phone)
    const data=host(!phone,phone)
    data.settings[0].settings.push({key:'hide',label:'Hide controls after',values:['2 seconds'],index:0})
    const online=data.settings[0].settings.find(s=>s.key==='online')
    online.index=1
    await page.emulateMedia({reducedMotion:'reduce'})
    const sample={...video(),id:2,state:'paused'}
    await patch(page,{settings:data.settings,video:sample,facts:{id:2,detail:{description:'A storm near the coast.',episodes:[]}}})
    const title=page.locator('.pause-title')
    await title.waitFor({timeout:5500})
    assert.equal(await title.locator('h1').textContent(),'The Rain')
    assert.equal(await title.locator('.pause-episode').count(),0)
    assert.equal(await title.locator('.pause-story').textContent(),'A storm near the coast.')
    await page.evaluate(()=>window.dispatchEvent(new Event('offline')))
    await title.locator('.pause-story').waitFor({state:'detached'})
    await shot(page,phone?'ui-phone-pause':'ui-tv-pause')
    if(phone){
      const c=await page.context().newCDPSession(page)
      await c.send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[{x:167,y:150}]})
      await c.send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]})
      await c.detach()
    }else await page.keyboard.press('ArrowDown')
    await title.waitFor({state:'hidden'})
    assert.equal((await sent(page,'pause')).length,0)
  }
})
test('Moments shares just the captured timestamp and requires an explicit action',async t=>{
  const page=await launch(t)
  await patch(page,{video:video(),party:{role:'off'}})
  const button=name=>page.getByRole('button',{name,exact:true})
  await button('Moments').click()
  const dialog=page.getByRole('dialog',{name:'Moments'})
  await dialog.waitFor()
  assert.equal(await dialog.getByRole('button').count(),2)
  assert.equal(await dialog.locator('time').first().textContent(),'5:27')
  assert.doesNotMatch(await dialog.innerText(),/Set A|Set B|Save moment|Repeat a section|Clear/)
  await patch(page,{video:{...video(),time:357000}})
  assert.equal((await sent(page,'shareMoment')).length,0)
  assert.equal((await sent(page,'bookmarks')).length,0)
  await shot(page,'ui-moments-room')
  await button('Share with room').click()
  assert.deepEqual(await sent(page,'shareMoment'),[{action:'shareMoment',id:1,position:327000}])
  for(const command of ['share','seek','play','pause','loop','host'])assert.equal((await sent(page,command)).length,0)
  await patch(page,{party:{role:'off',connecting:true}})
  await button('Starting room…').waitFor()
  assert.equal(await button('Starting room…').isDisabled(),true)
  await page.keyboard.press('Escape')
  assert.equal((await sent(page,'leave')).length,1)
  await patch(page,{party:{role:'off'}})
  await button('Moments').click()
  await button('Share with room').click()
  await patch(page,{party:{role:'off',message:'Connect to Wi-Fi first.'}})
  await dialog.getByRole('alert').waitFor()
  await button('Share with room').click()
  await patch(page,{party:{role:'host',members:1,title:'Test film',room:'AB0001'}})
  await page.getByRole('dialog',{name:'Watch Party'}).waitFor()
  await button('Close Watch Party').click()
  await button('Moments').click()
  await button('Share with room').click()
  assert.deepEqual((await sent(page,'shareMoment')).at(-1),{action:'shareMoment',id:1,position:357000})
  assert.equal((await sent(page,'newCode')).length,0)
  await button('Close Watch Party').click()
  await patch(page,{party:{role:'guest',title:'Test film'}})
  await button('Moments').waitFor({state:'detached'})
  await page.keyboard.press('b')
  assert.equal(await dialog.count(),0)
})
test('Cinema transport matches the desktop structure and centres the buttons on TV and phones',async t=>{
  for(const [name,width,height,tv,phone,compat] of [
    ['desktop',1280,720,false,false,false],['tv',1280,720,true,false,false],
    ['tv7',960,540,true,false,true],['phone',854,393,false,true,false],
    ['phone7',640,360,false,true,true],['small',568,320,false,true,false]
  ]){
    const data=sharingHost(tv,phone)
    data.settings[0].settings.find(s=>s.key==='layout').index=0
    const page=await launch(t,width,height,tv,phone,data,compat)
    if(compat)await withoutGrid(page)
    await patch(page,{video:{...video(),state:'paused'}})
    await page.locator('.player.cinema.shown .transport-center .center-play').waitFor()
    await page.waitForTimeout(380)
    const layout=await page.locator('.player.cinema').evaluate(node=>{
      const rect=el=>{const {x,y,width:w,height:h}=el.getBoundingClientRect()
        return {name:el.getAttribute('aria-label'),x,y,w,h,cx:x+w/2,cy:y+h/2}}
      const row=selector=>Array.from(node.querySelectorAll(selector),rect).filter(b=>b.w&&b.h)
      const header=row('.cinema-top .end-tools .tool:not(.volume-rail *)')
      const center=row('.transport-center > button')
      const footer=row('.cinema-bar > button')
      return {header,center,footer,title:rect(node.querySelector('.cinema-title'))}
    })
    const detail=JSON.stringify({name,layout})
    assert.equal(layout.center.length,3,detail)
    const [back,play,ahead]=layout.center
    assert.ok(Math.abs(play.cx-width/2)<1&&Math.abs(play.cy-height/2)<1,detail)
    assert.ok(Math.abs(play.cx-back.cx-(ahead.cx-play.cx))<1,detail)
    for(const group of [layout.header,layout.center,layout.footer]){
      assert.ok(group.length>=2,detail)
      for(const [i,b] of group.entries()){
        assert.ok(b.x>=-1&&b.y>=-1&&b.x+b.w<=width+1&&b.y+b.h<=height+1,detail)
        assert.ok(Math.abs(b.cy-group[0].cy)<=1,detail)
        if(i)assert.ok(b.x>=group[i-1].x+group[i-1].w-1,detail)
      }
    }
    assert.ok(layout.header[0].x>=layout.title.x+layout.title.w-1,detail)
    assert.ok(layout.header[0].cy<back.y&&layout.footer[0].y>play.y+play.h,detail)
    assert.ok(layout.footer.some(b=>b.name==='Audio & Subtitles'),detail)
    assert.ok(layout.footer.some(b=>b.name==='Playback speed'),detail)
    const dot=await page.locator('.seek-grip').evaluate(el=>{
      const bb=el.getBoundingClientRect(),thumb=getComputedStyle(el,'::before')
      const rail=el.parentElement.getBoundingClientRect()
      return {x:(bb.x+bb.width/2-rail.x)/rail.width,size:parseFloat(thumb.width),height:parseFloat(thumb.height),
        hit:document.elementFromPoint(bb.x+bb.width/2,bb.y+bb.height/2)?.matches('input[aria-label=Seek]')}
    })
    assert.ok(Math.abs(dot.x-video().time/video().duration)<.001,JSON.stringify({name,dot}))
    assert.equal(dot.size,dot.height)
    assert.ok(Math.abs(dot.size-Math.min(26,Math.max(13,height*.0265)))<1,JSON.stringify({name,dot}))
    assert.equal(dot.hit,tv||phone)
    const center=page.locator('.transport-center .center-play')
    if(tv)await center.focus()
    else if(!phone)await center.hover()
    const style=await center.evaluate(el=>{
      const css=getComputedStyle(el)
      return [css.outlineWidth,css.borderWidth,css.boxShadow,css.backgroundColor]
    })
    assert.deepEqual(style,['0px','0px','none','rgba(0, 0, 0, 0)'],name)
    if(!phone&&!tv)await page.mouse.move(2,2)
    if(evidence)await shot(page,'cinema-'+name,60)
    await page.close()
  }
})
test('Cinema ignores the retired style preference and groups picture-in-picture, info and lock, with fullscreen on the lower row',async t=>{
  const page=await launch(t)
  const data=host(false,false)
  // A saved preference from an older installation must never cover the picture.
  data.settings[0].settings.push({key:'statistics',label:'Playback statistics',index:1,values:['Off','On']})
  const reading={...video(),width:3840,height:2160,fps:24,lost:0,info:[['Video','3840 × 2160'],['Audio source','AAC stereo'],['Decoded format','P010'],
    ['Measured speed','1.00×'],['A/V clock difference','+0.12 ms'],['Dropped frames','0 · 0 decoder, 0 renderer']]}
  const button=name=>page.getByRole('button',{name,exact:true})
  for(const style of [1,0]){
    data.settings[0].settings.find(s=>s.key==='layout').index=style
    await patch(page,{settings:data.settings,video:reading,party:{role:'off'}})
    await page.locator('.player.cinema').waitFor()
    assert.equal(await page.locator('.player.glass').count(),0)
    const tools=await page.locator('.end-tools .tool').evaluateAll(nodes=>nodes.map(node=>node.ariaLabel))
    const pip=tools.indexOf('Picture-in-picture')
    assert.deepEqual(tools.slice(pip,pip+3),['Picture-in-picture','Playback info','Lock controls'])
    assert.equal(await page.locator('header [aria-label=Fullscreen]').count(),0)
    assert.equal(await page.locator('.transport-end [aria-label=Fullscreen]').count(),1)
    const order=await page.locator('.cinema-bar button').evaluateAll(nodes=>nodes.map(node=>node.ariaLabel))
    assert.deepEqual(order,['Moments','Playback speed','Audio & Subtitles','Episodes','Next episode','Fullscreen'])
    assert.equal(await page.locator('.live-stat').count(),0)
    assert.doesNotMatch(await page.locator('.player').innerText(),/\d+\s+dropped\b|\d+(?:\.\d+)?\s+fps\b/i)
    await shot(page,'ui-controls-order-'+style)
    await button('Fullscreen').click()
    await button('Lock controls').click()
    await button('Unlock controls').click()
    await button('Playback info').click()
    await button('More details').waitFor()
    assert.equal(await page.getByText('P010').count(),0)
    assert.equal(await page.getByText('1.00×').count(),0)
    assert.equal(await page.getByText('3840 × 2160 · 24 fps',{exact:true}).count(),1)
    assert.equal(await page.getByText('Dropped frames',{exact:true}).count(),1)
    await shot(page,'ui-compact-info-'+style)
    await button('More details').click()
    await page.getByText('P010').waitFor()
    assert.equal(await page.getByText('1.00×').count(),1)
    await button('Fewer details').click()
    await button('Close Playback info').click()
    await button('Moments').click()
    await button('Close Moments').click()
  }
  assert.equal((await sent(page,'fullscreen')).length,2)
  assert.equal((await sent(page,'shareMoment')).length,0)
})
test('Windows accepts a click on played or unplayed time but ignores drag outside the thumb',async t=>{
  const page=await launch(t)
  const sample=video()
  await patch(page,{video:sample})
  const bar=page.getByRole('slider',{name:'Seek',exact:true})
  const tbox=await bar.boundingBox()
  const y=tbox.y+tbox.height/2,x=n=>tbox.x+tbox.width*n
  for(const frac of [.09,.77]){
    await page.mouse.click(x(frac),y)
    const command=(await sent(page,'seek')).at(-1)
    assert.ok(Math.abs(command.value-frac*sample.duration)<2000)
  }
  await page.mouse.click(x(.4),y,{button:'right'})
  await page.mouse.move(x(.05),y)
  await page.mouse.down()
  await page.mouse.move(x(.73),y)
  await page.mouse.move(x(.05),y)
  await page.mouse.up()
  await page.mouse.move(x(.48),y)
  await page.mouse.down()
  await page.keyboard.press('Escape')
  await page.mouse.up()
  assert.equal((await sent(page,'seek')).length,2)
  assert.equal((await sent(page,'pause')).length,0)
})
test('Windows seeks once on thumb release, ignores a bare swipe and cancels a lost grab',async t=>{
  const page=await launch(t)
  const sample=video()
  await patch(page,{video:sample})
  const bar=page.getByRole('slider',{name:'Seek',exact:true})
  const dot=page.locator('.seek-grip')
  await dot.waitFor()
  const track=await bar.boundingBox()
  const cy=track.y+track.height/2
  const x=n=>track.x+n*track.width
  const origin=x(sample.time/sample.duration)
  const thumb=await dot.boundingBox()
  approximate(thumb.x+thumb.width/2,origin)
  assert.equal(await dot.evaluate(el=>getComputedStyle(el,'::before').backgroundColor),'rgb(229, 9, 20)')
  await page.mouse.move(x(.73),cy)
  assert.equal(await bar.inputValue(),String(sample.time))
  assert.equal(await page.locator('.scrub-frame').count(),0)
  await page.mouse.move(x(.67),cy)
  await page.mouse.down()
  await page.mouse.move(x(.05),cy,{steps:14})
  await page.mouse.up()
  await page.mouse.move(185,235)
  await page.mouse.down()
  await page.mouse.move(840,245,{steps:10})
  await page.mouse.up()
  assert.equal((await sent(page,'pause')).length,0)
  assert.equal((await sent(page,'seek')).length,0)
  assert.equal(await bar.inputValue(),String(sample.time))
  await page.mouse.click(origin,cy)
  await page.mouse.move(origin,cy)
  await page.mouse.down()
  await page.mouse.move(x(.73),cy,{steps:5})
  await page.locator('.scrub-frame').waitFor()
  assert.equal((await sent(page,'seek')).length,0)
  await page.keyboard.press('Escape')
  await page.mouse.up()
  assert.equal((await sent(page,'stop')).length,0)
  assert.equal((await sent(page,'seek')).length,0)
  await page.mouse.move(origin,cy)
  await page.mouse.down()
  await page.mouse.move(x(.78),cy)
  await page.evaluate(()=>window.dispatchEvent(new Event('blur')))
  await page.mouse.up()
  assert.equal((await sent(page,'seek')).length,0)
  await page.mouse.move(origin,cy)
  await page.mouse.down()
  await page.mouse.move(x(.6),cy-60,{steps:6})
  // The engine can keep reporting time while the pointer owns the thumb.
  await patch(page,{video:{...sample,time:sample.time+800}})
  await page.locator('.scrub-frame').waitFor()
  assert.ok(Math.abs(Number(await bar.inputValue())-.6*sample.duration)<2300)
  assert.equal((await sent(page,'seek')).length,0)
  await shot(page,'ui-windows-seek',290)
  await page.mouse.up()
  const seeks=await sent(page,'seek')
  assert.equal(seeks.length,1)
  assert.ok(Math.abs(seeks[0].value-.6*sample.duration)<2300)
  await page.keyboard.press('ArrowRight')
  assert.deepEqual(await sent(page,'seekBy'),[{action:'seekBy',id:sample.id,value:10000}])
  await patch(page,{party:{role:'guest',title:'Last Tide'}})
  await dot.waitFor({state:'detached'})
  assert.ok(await bar.isDisabled())
  await page.mouse.click(origin,cy)
  assert.equal((await sent(page,'seek')).length,1)
  assert.equal((await sent(page,'seekBy')).length,1)
})
test('touchscreen swipe seeks on Android and requires the thumb on Windows',async t=>{
  for (const mobile of [false,true]){
    const page=await launch(t,900,411,false,mobile)
    const data=host(false,mobile)
    data.settings[0].settings.push({key:'gestures',index:1,values:['Off','On'],label:'Gestures'})
    await patch(page,{settings:data.settings,video:video()})
    await page.locator('.surface').waitFor()
    const client=await page.context().newCDPSession(page)
    const touch=async(type,x,y)=>client.send('Input.dispatchTouchEvent',{type,touchPoints:x==null?[]:[{x,y}]})
    await touch('touchStart',150,111)
    await touch('touchMove',530,112)
    await touch('touchEnd')
    assert.equal((await sent(page,'seek')).length,mobile?1:0)
    const box=await page.locator('input[aria-label=Seek]').boundingBox()
    const x=box.x+box.width*(mobile ? .63 : video().time/video().duration),y=box.y+box.height/2
    await touch('touchStart',x,y)
    await touch('touchMove',x+100,y)
    await touch('touchEnd')
    assert.equal((await sent(page,'seek')).length,mobile?2:1)
    await client.detach()
  }
})
test('Picture size stays with one screen during independent guest playback',async t=>{
  for(const [w,h,tv,phone] of [[1280,720,false,false],[800,360,false,true],[1280,720,true,false]]){
    const page=await launch(t,w,h,tv,phone)
    const id=2147483647
    const sample={...video(),sharedTitle:'Last Tide',audioOnly:false,localServer:true,id,mediaId:1,pictureSize:0}
    await patch(page,{server:{role:'guest',room:'DEF456',items:serverItems},video:sample})
    const button=name=>page.getByRole('button',{name,exact:true})
    const picker=async current=>{
      if(tv||phone)await button('Picture size').click()
      else{
        await button('Playback info').click()
        await page.getByRole('button',{name:'Controls',exact:true}).click()
        await page.getByRole('button',{name:/^Picture size/}).click()
      }
      assert.equal(await button(current).getAttribute('aria-pressed'),'true')
      assert.equal(await page.getByText('Only on this device for this video.').count(),1)
    }
    await picker('Fit')
    await button('Fill').click()
    await patch(page,{video:{...sample,pictureSize:1}})
    await picker('Fill')
    await button('Stretch').click()
    assert.deepEqual(await sent(page,'fit'),[1,2].map(value=>({action:'fit',id,value,mediaId:1})))
    for(const key of ['setting','pause','seek','partyControl','serverPlay'])assert.deepEqual(await sent(page,key),[])
  }
})
test('landscape controls fit phone, TV and desktop, including small windows',async t=>{
  const page=await launch(t,900,411,false,true)
  await patch(page,{video:video()})
  await page.locator('.player').waitFor()
  for(const [width,height] of [[900,411],[640,360],[780,360],[390,844],[1280,720],[1920,1080]]){
    await page.setViewportSize({width,height})
    await page.waitForTimeout(150)
    const overflow=await page.evaluate(()=>[...document.querySelectorAll('.transport button,.transport input')].filter(el=>{
      const b=el.getBoundingClientRect()
      return b.left<-.1||b.right>innerWidth+.1||b.top<-.1||b.bottom>innerHeight+.1
    }).map(el=>el.ariaLabel||el.textContent))
    assert.deepEqual(overflow,[],width+' × '+height)
    assert.equal(await page.locator('.live-stat').count(),0)
    if(width===900||width===390)await shot(page,'ui-controls-'+width)
  }
})
test('small anchored track menu selects tracks without starting video',async t=>{
  for(const [w,h,tv,phone] of [[1280,720,false,false],[1920,1080,true,false],[390,844,false,true],[640,360,false,true]]) {
    const page=await launch(t,w,h,tv,phone)
    await page.getByRole('button',{name:'Details for Last Tide'}).click()
    await page.locator('[data-detail-play]').waitFor()
    await patch(page,{streams:streams()})
    assert.equal(await page.getByRole('button',{name:'Preview',exact:true}).count(),0)
    assert.equal(await page.locator('.detail [aria-label="Audio & Subtitles"]').count(),0)
    assert.deepEqual(await page.locator('.detail [data-track-card]').evaluateAll(nodes=>nodes.map(n=>n.dataset.trackCard)),['audio','subtitles'])
    const audioCard=page.locator('[data-track-card=audio]')
    assert.equal((await audioCard.innerText()).split('English 5.1').length,2)
    await audioCard.click()
    const menu=page.locator('.language-popup')
    await menu.waitFor()
    await page.waitForTimeout(300)
    const b=await menu.boundingBox()
    assert.ok(b.x>=0&&b.y>=0&&b.x+b.width<=w+1&&b.y+b.height<=h+1,JSON.stringify(b))
    if(w>=1200)assert.ok(b.width<w*.46&&b.height<h*.53)
    if(w<h)assert.ok(b.height<h*.52)
    await shot(page,'ui-language-'+w,150)
    const audio=menu.locator('[data-kind=audio]')
    assert.match(await audio.locator('[aria-pressed=true]').textContent(),/English 5.1/)
    await audio.getByText('Tamil 5.1 (640kbps)',{exact:true}).click()
    assert.equal(await menu.locator('[data-kind=subtitles]').count(),0)
    assert.equal(await menu.locator('.language-tabs button').count(),0)
    await menu.locator('.track-close').click()
    await page.locator('[data-track-card=subtitles]').click()
    await page.getByRole('dialog',{name:'Subtitles',exact:true}).waitFor()
    assert.equal(await menu.locator('[data-kind=audio]').count(),0)
    const subs=menu.locator('[data-kind=subtitles]')
    await subs.getByText('Off',{exact:true}).click()
    assert.deepEqual((await sent(page,'preferTrack')).map(m=>[m.id,m.kind,m.track]),[[1,'audio',1],[1,'subtitles',-1]])
    await page.keyboard.press('Escape')
    await menu.waitFor({state:'detached'})
    if(w===1280)await page.waitForTimeout(3550)
    for(const action of ['play','restart','preview'])assert.equal((await sent(page,action)).length,0)
    await page.close()
  }
})

test('title preview keeps the episode page and closes before a track choice',async t=>{
  const page=await launch(t,1280,720,true)
  await page.locator('.hero-actions .secondary').click()
  await patch(page,{streams:streams()})
  await page.waitForFunction(()=>window.commands.some(c=>c.action==='preview'),null,{timeout:8500})
  assert.equal((await sent(page,'preview'))[0].id,1)
  await patch(page,{video:{id:1,sample:true,state:'playing'}})
  await page.locator('body.previewing .episodes').waitFor()
  assert.equal(await page.locator('.player').count(),0)
  await page.getByRole('button',{name:'Mute preview'}).click()
  assert.equal((await sent(page,'setting')).at(-1).index,0)
  await page.getByRole('button',{name:'Unmute preview'}).click()
  assert.equal((await sent(page,'stopPreview')).length,0)
  await page.locator('[data-track-card=audio]').click()
  assert.equal((await sent(page,'stopPreview')).length,1)
  await patch(page,{video:null})
  await page.keyboard.press('Escape')
  await page.locator('[data-detail-play]').click()
  assert.equal((await sent(page,'play')).at(-1).id,1)
})
test('low memory and reduced motion suppress automatic previews',async t=>{
  // Apply each preference before the other window starts. A slow second
  // launch can otherwise let the first window request an ordinary preview.
  const a=await launch(t)
  await a.emulateMedia({reducedMotion:'reduce'})
  const b=await launch(t)
  await b.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'low',index:1})))
  await b.locator('body[data-low=true]').waitFor()
  for(const page of [a,b])await page.locator('.hero-actions .secondary').click()
  await b.waitForTimeout(3700)
  for(const page of [a,b])assert.equal((await sent(page,'preview')).length,0)
})
test('poster hover stays flat and limited motion still works',async t=>{
  const page=await launch(t)
  const tile=page.locator('.scroller .poster-face').first()
  await tile.scrollIntoViewIfNeeded()
  const box=await tile.boundingBox()
  const move=(u,v)=>page.mouse.move(box.x+box.width*u,box.y+box.height*v)
  for(const x of [.17,.8]){
    await move(x,.3)
    await page.waitForTimeout(190)
    assert.equal(await page.locator('[data-depth],[data-parallax]').count(),0)
    assert.equal(await tile.evaluate(el=>new DOMMatrix(getComputedStyle(el).transform).is2D),true)
  }
  await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'low',index:1})))
  await page.waitForSelector('body[data-low=true]')
  await move(.31,.33)
  assert.equal(await page.locator('[data-depth]').count(),0)
  assert.equal(await tile.evaluate(el=>getComputedStyle(el).transitionDuration),'0s')
  await patch(page,{device:{...host(false,false).device,compactMotion:true}})
  await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'low',index:0})))
  await page.locator('body[data-low=false][data-light=true]').waitFor()
  await move(.71,.4)
  await page.waitForTimeout(130)
  assert.equal(await page.locator('[data-depth]').count(),0)
  assert.equal(await page.locator('.hero>.art').evaluate(el=>getComputedStyle(el).animationName),'none')
  const tv=await launch(t,1280,720,true)
  await tv.locator('.scroller .poster-face').first().hover()
  assert.equal(await tv.locator('[data-depth]').count(),0)
})

test('portrait sheets follow a downward pull, cancel cleanly and ignore horizontal drags',async t=>{
  const page=await launch(t,390,844,false,true)
  const client=await page.context().newCDPSession(page)
  const touch=(type,x,y)=>client.send('Input.dispatchTouchEvent',{type,touchPoints:x==null?[]:[{x,y}]})
  const pull=async(x,y,distance)=>{
    await touch('touchStart',x,y)
    for(const dy of [12,27,distance])await touch('touchMove',x,y+dy)
  }
  await page.getByRole('button',{name:'Details for Last Tide'}).tap()
  const detail=page.locator('.detail')
  await detail.waitFor()
  await page.waitForTimeout(450)
  await touch('touchStart',100,120)
  await touch('touchMove',235,132)
  await touch('touchEnd')
  assert.ok(await detail.isVisible())
  await pull(160,115,45)
  await page.locator('.detail[data-pulling]').waitFor()
  assert.match(await detail.evaluate(el=>el.style.transform),/^translateY\(/)
  await touch('touchCancel')
  await page.locator('[data-pulling]').waitFor({state:'detached'})
  assert.equal(await detail.evaluate(el=>el.style.transform),'')
  await page.waitForTimeout(370)
  await pull(155,113,130)
  await shot(page,'ui-swipe-detail',50)
  await touch('touchEnd')
  await detail.waitFor({state:'detached'})
  await page.locator('.bottom-bar [aria-label=Settings]').tap()
  const handle=page.locator('.panel-header')
  await handle.waitFor()
  await page.waitForTimeout(440)
  const top=await handle.boundingBox()
  assert.ok(top.y<48)
  assert.equal(await page.getByRole('region',{name:'Settings'}).count(),1)
  await page.getByRole('button',{name:'Back',exact:true}).tap()
  await handle.waitFor({state:'detached'})
  assert.equal((await sent(page,'play')).length,0)
  assert.equal((await sent(page,'setting')).length,0)
})

test('Home starts one sample, keeps controls visible and stops for details', async t=>{
  for(const [w,h,tv,phone] of [[1366,768,false,false],[390,844,false,true],[1280,720,true,false]]){
    const page=await launch(t,w,h,tv,phone)
    await page.waitForFunction(()=>window.commands.some(c=>c.action==='preview'),null,{timeout:6500})
    const attempts=await sent(page,'preview')
    assert.deepEqual(attempts.map(c=>c.id),[1])
    if(phone){
      const edge=await page.locator('.hero').evaluate(el=>Math.min(1000,Math.ceil(el.getBoundingClientRect().bottom*1000/innerHeight)))
      assert.equal(attempts[0].bottom,edge)
    }else assert.equal(attempts[0].bottom,0)
    await patch(page,{video:{id:1,state:'playing',sample:true}})
    await page.locator('body.previewing .hero .preview-sound').waitFor()
    if(phone){
      const filter=page.locator('.home-filters button').first()
      assert.ok(await filter.evaluate(el=>{
        const b=el.getBoundingClientRect()
        return el.contains(document.elementFromPoint(b.left+b.width/2,b.top+b.height/2))
      }))
    }
    await page.getByRole('button',{name:'Mute preview'}).click()
    await page.getByRole('button',{name:'Unmute preview'}).click()
    assert.equal((await sent(page,'stopPreview')).length,0)
    await page.getByRole('button',{name:'Details for Last Tide'}).click()
    await page.locator('.detail').waitFor()
    assert.equal((await sent(page,'stopPreview')).length,1)
    await patch(page,{video:null})
    await page.locator('[data-track-card=audio]').click()
    await page.getByText('Reading audio…').waitFor()
    await patch(page,{streams:streams()})
    await page.locator('.language-choice').first().waitFor()
    assert.equal((await sent(page,'play')).length,0)
    await page.close()
  }
})

test('A delayed or empty probe never hides language selection or starts a film',async t=>{
  const page=await launch(t)
  const device={...host(false,false).device,subtitleFile:true}
  await patch(page,{device})
  await page.getByRole('button',{name:'Details for Last Tide'}).click()
  await page.locator('[data-track-card=subtitles]').click()
  await patch(page,{streams:{...streams(),id:99}})
  await page.getByText('Reading subtitles…').waitFor()
  await patch(page,{streams:{...streams(),audio:[],subtitles:[]}})
  await page.getByRole('button',{name:'Check again'}).click()
  assert.equal((await sent(page,'inspect')).at(-1).id,1)
  await page.getByRole('button',{name:'Add subtitle file'}).click()
  assert.deepEqual((await sent(page,'titleSubtitle')).map(v=>v.id),[1])
  await patch(page,{streams:streams()})
  await page.locator('.track-close').click()
  await page.locator('[data-track-card=audio]').click()
  await page.locator('.language-column').getByText('Tamil 5.1 (640kbps)',{exact:true}).click()
  await page.locator('.track-close').click()
  await page.locator('[data-track-card=subtitles]').click()
  await page.locator('.language-column[data-kind=subtitles]').getByText('Tamil',{exact:true}).click()
  assert.deepEqual((await sent(page,'preferTrack')).map(v=>v.track),[1,-2])
  for(const action of ['play','restart','preview'])assert.equal((await sent(page,action)).length,0)
})

test('A confirmed movie poster replaces an unavailable IMDb backdrop without hiding cast details',async t=>{
  const page=await launch(t,1366,768)
  const movie={...items[1],title:'Morning Light'}
  await page.route('**/matched/2/backdrop',route=>route.fulfill({status:404,body:''}))
  await patch(page,{library:{items:[movie],rows:[{current:0,entries:[0]}],shelves:[]}})
  await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'online',index:1})))
  const detail={id:'tt1234567',cast:'An actor',description:'An early start.',genres:'Drama',episodes:[]}
  await patch(page,{facts:{id:movie.id,detail}})
  await page.locator('.hero .matched-art.loaded[data-file="./matched/2/poster"]').waitFor()
  assert.match(await page.locator('.hero').innerText(),/An actor/)
  await patch(page,{facts:{id:movie.id,detail:null,offline:true}})
  await page.locator('.hero .matched-art').waitFor({state:'detached'})
})

test('Movie artwork stays local by default and matched images use catalog IDs',async t=>{
  const page=await launch(t,1366,768)
  const movie={...items[1],title:'Haiku 2026'}
  const lib={items:[movie],rows:[{current:0,entries:[0]}],shelves:[]}
  const detail={id:'tt1234567',cast:'Some cast',description:'A short story.',year:'2026',genres:'Drama',episodes:[]}
  await patch(page,{library:lib})
  await page.getByRole('button',{name:'Details for Haiku 2026'}).waitFor()
  assert.equal(await page.locator('.hero h1').innerText(),'Haiku 2026')
  assert.equal(await page.locator('img[src*="matched/"]').count(),0)
  await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'online',index:1})))
  await patch(page,{facts:{id:movie.id,detail}})
  await page.locator('.hero .matched-art.loaded').waitFor()
  await page.locator('.hero .has-logo').waitFor()
  assert.equal(await page.locator('.hero .title-logo').getAttribute('data-file'),'./matched/2/logo')
  assert.equal(await page.locator('.hero .matched-art').getAttribute('data-file'),'./matched/2/backdrop')
  const cover=await page.locator('.hero .matched-art').elementHandle()
  await patch(page,{facts:{id:movie.id,detail:null,pending:false}})
  assert.ok(await cover.evaluate(node=>node.isConnected&&node.classList.contains('loaded')))
  assert.match(await page.locator('.hero').innerText(),/A short story/)
  await patch(page,{facts:{id:movie.id,detail:null,offline:true}})
  await page.locator('.hero .matched-art').waitFor({state:'detached'})
  assert.equal(await page.locator('.hero h1').innerText(),'Haiku 2026')
  assert.equal(await page.getByText('A short story.').count(),0)
})

test('A preview can defer a local poster without permanently blanking the rail',async t=>{
  const page=await launch(t,1366,768)
  let count=0
  await page.route('**/art/88/card',route=>{
    if(++count===1)return route.fulfill({status:404,body:''})
    return route.fallback()
  })
  const movie={...items[1],id:88,title:'Haiku 2026'}
  const library={items:[items[0],movie],rows:[{current:0,entries:[0]},{current:1,entries:[1]}],shelves:[]}
  await patch(page,{library,video:{id:1,state:'playing',sample:true}})
  const card=page.locator('.poster[data-poster="88"]')
  await card.locator('img[data-deferred]').waitFor({state:'attached'})
  assert.equal(await card.locator('strong').textContent(),'Haiku 2026')
  assert.equal(count,1)
  await patch(page,{video:null})
  await card.locator('img.loaded').waitFor()
  assert.equal(count,2)
  assert.equal(await card.locator('[data-deferred]').count(),0)
})

test('Series artwork yields to pinned local scenes and goes away offline',async t=>{
  const page=await launch(t,1366,768)
  await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'online',index:1})))
  await page.getByRole('button',{name:'Details for Last Tide'}).click()
  const facts={id:1,detail:{id:'tt1234567',year:'2026',episodes:[]}}
  await patch(page,{facts})
  await page.locator('.series-art .matched-art.loaded').waitFor()
  const library={items,rows,shelves}
  await patch(page,{library:{...library,scenes:{1:45000}}})
  await page.locator('.series-art img[src="./art/1/scene"].loaded').waitFor()
  assert.equal(await page.locator('.series-art .matched-art').count(),0)
  await patch(page,{library})
  await page.locator('.series-art .matched-art.loaded').waitFor()
  const cover=await page.locator('.series-art .matched-art').elementHandle()
  await patch(page,{facts:{id:1,detail:null,pending:false}})
  assert.ok(await cover.evaluate(node=>node.isConnected&&node.classList.contains('loaded')))
  await patch(page,{facts:{id:1,detail:null,offline:true}})
  await page.locator('.series-art .matched-art').waitFor({state:'detached'})
  await page.locator('.series-art .character.loaded').waitFor()
})

test('Go to time validates exact positions and never starts paused playback', async t=>{
  for(const [w,h,tv,phone] of [[1280,720,false,false],[390,844,false,true],[1280,720,true,false]]){
    const page=await launch(t,w,h,tv,phone)
    await patch(page,{video:{...video(),state:'paused',duration:7200000}})
    await page.locator('.player').waitFor()
    if(!tv&&!phone)await page.keyboard.press('Control+t')
    else{
      await page.getByRole('button',{name:'Playback info',exact:true}).click()
      await page.getByRole('button',{name:'Controls',exact:true}).click()
      await page.getByRole('button',{name:'Go to time',exact:true}).click()
    }
    const input=page.locator('.jump-time input')
    await input.waitFor()
    for(const value of ['3:60','2:00:00','-1','1:2:3:4','']){
      await input.fill(value)
      assert.ok(await page.locator('.jump-time button').isDisabled())
      await input.press('Enter')
    }
    assert.equal((await sent(page,'seek')).length,0)
    await input.fill('1:02:03')
    await input.press('Enter')
    await page.locator('.jump-time').waitFor({state:'detached'})
    assert.deepEqual((await sent(page,'seek')).map(c=>c.value),[3723000])
    assert.equal((await sent(page,'pause')).length,0)
    await page.close()
  }
})

test('Skip prompts use only real chapter ends and never control a guest clock',async t=>{
  const page=await launch(t)
  const marked={...video(),time:5000,chapters:[[0,'Intro'],[65000,'Recap'],[105000,'The Coast']]}
  await patch(page,{video:marked})
  await page.getByRole('button',{name:'Skip Intro'}).click()
  await patch(page,{video:{...marked,time:68000}})
  await page.getByRole('button',{name:'Skip Recap'}).waitFor()
  await page.keyboard.press('s')
  assert.deepEqual((await sent(page,'seek')).map(c=>c.value),[65000,105000])
  for(const chapters of [[],[[0,'Intro']],[[0,'Opening scene'],[65000,'Act I']],[[0,'Intro'],[800000,'Act I']]]){
    await patch(page,{video:{...marked,chapters}})
    await page.locator('.skip-cue').waitFor({state:'detached'})
  }
  await patch(page,{party:{role:'guest'},video:marked})
  await page.keyboard.press('Control+t')
  assert.equal(await page.locator('.skip-cue,.jump-time').count(),0)
  assert.equal((await sent(page,'seek')).length,2)
})

test('Keyboard shortcuts persist, seek quietly both ways and reset without changing media speed',async t=>{
  const state=host(false,false)
  state.settings[0].settings.push({key:'hide',label:'Hide controls after',index:0,values:['1 second']})
  const page=await launch(t,1280,720,false,false,state)
  const key=label=>page.getByRole('button',{name:label+' key',exact:true})
  const settings=async()=>{
    await page.locator('.navbar [aria-label=Settings]').click()
    await page.getByLabel('Search settings').fill('shortcuts')
  }
  await settings()
  await key('Forward 10 seconds').click()
  await key('Back 10 seconds').click()
  await key('Full screen').click()
  assert.equal(await key('Full screen').innerText(),'F11')
  await page.reload()
  await patch(page,{video:video()})
  await page.locator('.player.hidden').waitFor()
  await page.keyboard.press('l')
  await page.locator('.seek-notice.right').waitFor()
  await assertClearDelta(page,'+10 s')
  await page.keyboard.press('j')
  await page.locator('.seek-notice.left').waitFor()
  await assertClearDelta(page,'−10 s')
  assert.equal(await page.locator('.player.shown').count(),0)
  await page.keyboard.press('Shift+ArrowRight')
  await page.keyboard.press('Control+ArrowLeft')
  assert.deepEqual((await sent(page,'seekBy')).map(c=>c.value),[10000,-10000,3000,-60000])
  assert.deepEqual(await sent(page,'audioDelay'),[])
  assert.deepEqual(await sent(page,'pause'),[])
  await page.keyboard.press('f')
  await page.keyboard.press('F11')
  assert.equal((await sent(page,'fullscreen')).length,1)
  await patch(page,{video:null})
  await settings()
  await page.getByText('Reset keyboard shortcuts',{exact:true}).click()
  assert.equal(await key('Full screen').innerText(),'F')
  assert.equal(await key('Forward 10 seconds').innerText(),'Right')
  assert.equal(await key('Back 10 seconds').innerText(),'Left')
  assert.deepEqual(await sent(page,'rate'),[])
})

test('Keyboard shortcuts adjust sync and speed, and distinguish Escape from Close',async t=>{
  const page=await launch(t)
  await patch(page,{video:video()})
  await page.locator('.player').waitFor()
  await page.keyboard.press('Enter')
  assert.equal((await sent(page,'pause')).length,1)
  for(const k of ['k','k','j','g','h',']','[','=','Escape'])await page.keyboard.press(k)
  const values=async key=>(await sent(page,key)).map(c=>c.value)
  assert.deepEqual(await values('audioDelay'),[50,100,50])
  assert.deepEqual(await values('delay'),[-50,0])
  assert.deepEqual(await values('rate'),[1.1,.9,1])
  assert.equal((await sent(page,'stop')).at(-1).escape,true)
  await page.getByRole('button',{name:'Close video'}).click()
  assert.equal((await sent(page,'stop')).at(-1).escape,undefined)
})

test('Android hides keyboard shortcut settings while keeping the Settings panel usable',async t=>{
  for(const [tv,phone] of [[false,true],[true,false]]){
    const page=await launch(t,tv?1280:390,tv?720:844,tv,phone)
    await page.locator((phone?'.bottom-bar':'.navbar')+' [aria-label=Settings]').click()
    assert.equal(await page.locator('.keyboard-settings').count(),0)
    await page.getByLabel('Search settings').fill('keyboard')
    assert.equal(await page.locator('.keyboard-settings').count(),0)
    assert.match(await page.locator('.panel').innerText(),/No settings found/)
    await page.close()
  }
})

test('Home and film stay still with the pointer and the selectors sit below Play',async t=>{
  const page=await launch(t,1366,768)
  await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'previews',index:0})))
  const tools=await page.locator('.navbar .trailing button').evaluateAll(list=>list.map(n=>n.ariaLabel))
  assert.equal(tools.indexOf('Add video')+1,tools.indexOf('Settings'))
  assert.equal(await page.locator('.leading [aria-label="Add video"]').count(),0)
  await page.mouse.move(1170,240)
  await page.locator('[aria-label="Next title"]').click()
  await page.getByRole('button',{name:'More Info',exact:true}).click()
  await page.locator('.film .detail-art .art.loaded').waitFor()
  const groups=host(false,false).settings
  for(const s of groups[0].settings){if(s.key==='online')s.index=1;if(s.key==='previews')s.index=0}
  await patch(page,{settings:groups,streams:{...streams(),id:2},facts:{id:2,detail:{id:'tt1234567',description:'A short story.',cast:'Small Name, Test Name',episodes:[],portraits:[
    {index:0,name:'Small Name',author:'Test author',licence:'CC0',source:'Source',terms:'Terms'}
  ]}}})
  const audio=page.locator('.inline-languages .language-card').first()
  await audio.waitFor()
  await page.mouse.move(1160,265)
  await page.waitForTimeout(490)
  assert.equal(await page.locator('[data-parallax],[data-depth]').count(),0)
  const play=await page.locator('[data-detail-play]').boundingBox()
  const menu=await audio.boundingBox()
  const more=await page.locator('.full-details').boundingBox()
  assert.ok(menu.y>=play.y+play.height&&menu.y+menu.height<more.y)
  await audio.click()
  await page.locator('.language-choice').first().waitFor()
  assert.equal((await sent(page,'play')).length,0)
  await page.keyboard.press('Escape')
  const actor=page.locator('.cast-section .cast-photo img')
  await actor.scrollIntoViewIfNeeded()
  await page.waitForFunction(()=>document.querySelector('.cast-section .cast-photo img')?.naturalWidth>0)
  assert.equal(await actor.evaluate(el=>getComputedStyle(el.parentElement).borderRadius),'50%')
  assert.equal(await page.locator('.cast-list li').count(),2)
  assert.equal(await page.locator('.cast-section details, .cast-section summary, .cast-section a').count(),0)
  assert.doesNotMatch(await page.locator('.detail').textContent(),/Photo credits|Wikimedia|Test author|CC0/)
  await page.locator('.detail [aria-label="Settings"]').click()
  await page.getByText('Open-source licences',{exact:true}).click()
  const images=page.getByRole('button',{name:'Cast images',exact:true})
  await images.click()
  const notice=page.locator('.licence-text')
  assert.match(await notice.textContent(),/Small Name · Test author\nCC0\nSource\nTerms/)
  await page.evaluate(()=>window.dispatchEvent(new Event('offline')))
  await images.waitFor({state:'detached'})
  assert.doesNotMatch(await notice.textContent(),/Test author/)
})

test('Scroll and return keeps verified posters and credits without fetching them again',async t=>{
  const page=await launch(t,1280,720)
  const requests=[]
  page.on('request',req=>{if(req.url().includes('/matched/'))requests.push(req.url())})
  const first={id:'tt1234567',cast:'A Name',rating:'8.5',description:'Still here',episodes:[]}
  const second={id:'tt1234568',cast:'B Name',rating:'7.3',description:'Second title',episodes:[]}
  await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'online',index:1})))
  await patch(page,{facts:{id:1,detail:first}})
  await page.locator('.hero .matched-art.loaded').waitFor()
  await page.keyboard.press('ArrowDown')
  await page.locator('.deck-focus .matched-art.loaded').waitFor()
  await page.locator('.deck-meta').getByText('Still here').waitFor()
  await page.keyboard.press('ArrowRight')
  await patch(page,{facts:{id:4,detail:second}})
  await page.locator('.deck-meta').getByText('Second title').waitFor()
  await page.locator('.deck-before .matched-art.loaded').waitFor()
  await page.keyboard.press('ArrowLeft')
  await patch(page,{facts:{id:1,detail:null,pending:true}})
  await page.locator('.deck-meta').getByText('Still here').waitFor()
  await page.locator('.deck-focus .matched-art.loaded').waitFor()
  await patch(page,{facts:{id:1,detail:first}})
  assert.equal(requests.filter(u=>u.endsWith('/1/poster')).length,1)
  assert.equal(requests.filter(u=>u.endsWith('/1/backdrop')).length,1)
  await patch(page,{facts:{id:1,detail:null,offline:true}})
  await page.locator('.matched-art').first().waitFor({state:'detached'})
  assert.equal(await page.getByText('Still here').count(),0)
  assert.equal(await page.getByText('Second title').count(),0)
  await page.keyboard.press('ArrowUp')
  await page.locator('.feed').waitFor()
  await page.mouse.move(540,650)
  await page.mouse.wheel(0,210)
  await page.waitForFunction(()=>document.querySelector('.feed')?.scrollTop>20)
  assert.equal(await page.locator('.deck').count(),0)
})

test('end of episode uses the source clock, never advances a stale title or resumes the next episode',async t=>{
  const page=await launch(t,1280,720,true)
  const base=video()
  const update=(remaining,state='playing')=>patch(page,{video:{...base,time:base.duration-remaining,state}})
  await update(10500)
  assert.equal(await page.locator('[data-next]').count(),0)
  await update(9340)
  const badge=page.locator('.video-line .next-episode.advancing')
  await badge.waitFor()
  assert.equal(await badge.locator('strong').innerText(),'10')
  const pos=await badge.boundingBox()
  const clock=await page.locator('.remaining').boundingBox()
  assert.ok(pos.y+pos.height<=clock.y&&Math.abs((pos.x+pos.width)-(clock.x+clock.width))<2)
  await update(2680)
  await page.getByText('3',{exact:true}).first().waitFor()
  assert.equal(await page.locator('.remaining').innerText(),'−0:03')
  await shot(page,'ui-next',200)
  await update(2680,'paused')
  assert.equal(await page.locator('.next-episode.advancing').count(),0)
  await update(18000)
  assert.equal(await page.locator('.next-episode.advancing').count(),0)
  await page.getByRole('button',{name:'Next episode',exact:true}).click()
  assert.equal((await sent(page,'nextEpisode')).at(-1).id,1)
  await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'autonext',index:0})))
  await update(4500)
  assert.equal(await page.locator('.next-episode.advancing').count(),0)
  await update(0,'ended')
  await page.locator('[data-next]:not(.advancing):focus').waitFor()
  await page.keyboard.press('Enter')
  assert.equal((await sent(page,'nextEpisode')).length,2)
  assert.equal((await sent(page,'play')).length,0)
  await page.keyboard.press('Escape')
  assert.equal((await sent(page,'stop')).length,1)
})

test('Film preview resumes after a scroll, keeping the same poster and releasing it on a track choice',async t=>{
  const page=await launch(t)
  await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'online',index:1})))
  await page.locator('.scroller [data-poster="2"] .poster-face').first().click()
  await patch(page,{facts:{id:2,detail:{id:'tt1234567',cast:'Mia, Taylor',description:'Here to stay',episodes:[]}},streams:{...streams(),id:2}})
  const poster=page.locator('.film .detail-art .matched-art.loaded')
  await poster.waitFor()
  const src=await poster.getAttribute('src')
  const frame=page.locator('.detail')
  await frame.evaluate(el=>el.scrollTop=el.scrollHeight)
  await page.waitForTimeout(2200)
  assert.equal((await sent(page,'preview')).length,0)
  await frame.evaluate(el=>el.scrollTop=0)
  await page.waitForFunction(()=>window.commands.some(c=>c.action==='preview'&&c.id===2))
  await patch(page,{video:{id:2,sample:true,state:'playing'}})
  await page.locator('.detail .preview-sound').waitFor()
  await page.waitForFunction(()=>getComputedStyle(document.querySelector('.film .matched-art')).opacity==='0')
  await frame.evaluate(el=>el.scrollTop=el.scrollHeight)
  await page.waitForFunction(()=>window.commands.some(c=>c.action==='stopPreview'))
  await patch(page,{video:null})
  await frame.evaluate(el=>el.scrollTop=0)
  assert.equal(await poster.getAttribute('src'),src)
  await page.waitForFunction(()=>window.commands.filter(c=>c.action==='preview'&&c.id===2).length===2)
  await page.locator('.inline-languages .language-card').first().click()
  await page.keyboard.press('Escape')
  await page.waitForTimeout(2100)
  assert.equal((await sent(page,'preview')).length,3)
  assert.equal((await sent(page,'play')).length,0)
  assert.equal(await poster.getAttribute('src'),src)
})

test('Appearance follows System, accepts custom colours, and retains original video colours',async t=>{
  for(const [w,h,tv,phone] of [[1280,720,false,false],[390,844,false,true],[1280,720,true,false]]){
    const page=await launch(t,w,h,tv,phone)
    const data=host(tv,phone)
    data.settings.unshift({name:'Appearance',settings:[
      {key:'theme',label:'Theme',index:0,values:['Dark','Light','OLED Black','Monochrome','System']},
      {key:'accent',label:'Accent colour',index:0,values:['Red','Custom']},
      {key:'motion',label:'Animations',index:0,values:['System','Reduced','Off']}
    ]})
    await page.evaluate(groups=>{
      const base=window.OpenPlayer.postMessage
      window.OpenPlayer.postMessage=raw=>{
        const cmd=JSON.parse(raw)
        base(raw)
        if(cmd.action==='setting'){
          const s=groups[0].settings.find(x=>x.key===cmd.key)
          if(s){s.index=cmd.index;if(s.key==='accent'&&s.index){s.values[1]='#'+(s.index-1).toString(16).padStart(6,'0').toUpperCase();s.index=1}}
          window.playerEvent({settings:structuredClone(groups)})
        }
      }
      window.playerEvent({settings:structuredClone(groups)})
    },data.settings)
    await page.locator((phone?'.bottom-bar':'.navbar')+' [aria-label=Settings]').click()
    const theme=page.locator('[data-setting=theme]')
    await theme.click()
    await page.locator('.theme-sample').filter({hasText:'Light'}).click()
    await page.locator('html[data-theme=light]').waitFor()
    await page.keyboard.press('Escape')
    await page.locator('.panel').waitFor({state:'detached'})
    assert.equal(await page.locator('.hero').evaluate(el=>getComputedStyle(el).color),'rgb(255, 255, 255)')
    assert.equal(await page.locator('.hero .art').first().evaluate(el=>getComputedStyle(el).filter),'none')
    await shot(page,'ui-light-'+(tv?'tv':phone?'phone':'desktop'))
    await page.locator((phone?'.bottom-bar':'.navbar')+' [aria-label=Settings]').click()
    await theme.click()
    await shot(page,'ui-themes-'+(tv?'tv':phone?'phone':'desktop'))
    await page.getByRole('button',{name:'System',exact:true}).click()
    await patch(page,{systemDark:true})
    await page.locator('html[data-theme=dark]').waitFor()
    await patch(page,{systemDark:false})
    await page.locator('html[data-theme=light]').waitFor()
    await page.locator('[data-setting=accent]').click()
    const hex=page.locator('[aria-label="Hex colour"]')
    await hex.fill('X')
    assert.ok(await page.getByText('Apply',{exact:true}).isDisabled())
    await page.getByRole('button',{name:'Violet',exact:true}).click()
    assert.equal(await hex.inputValue(),'996BFF')
    await hex.fill('#00BF80')
    if(tv){
      await page.locator('[aria-label="Blue channel"]').focus()
      await page.keyboard.press('ArrowRight')
      assert.equal(await hex.inputValue(),'00BF81')
    }
    await shot(page,'ui-colours-'+(tv?'tv':phone?'phone':'desktop'))
    await page.getByText('Apply',{exact:true}).click()
    const colour=()=>page.evaluate(()=>document.documentElement.style.getPropertyValue('--red'))
    assert.equal(await colour(),tv?'#00BF81':'#00BF80')
    await theme.click()
    await page.getByText('Monochrome',{exact:true}).click()
    assert.equal(await colour(),'#FFFFFF')
    await theme.click()
    await page.getByText('OLED Black',{exact:true}).click()
    assert.equal(await colour(),tv?'#00BF81':'#00BF80')
    assert.equal(await page.locator('body').evaluate(el=>getComputedStyle(el).backgroundColor),'rgb(0, 0, 0)')
  }
})

test('Movie and series finale keep the last scene, expose credits and offer local choices without autoplay',async t=>{
  for(const [w,h,tv,phone] of [[1280,720,false,false],[854,390,false,true],[1280,720,true,false]]){
    const page=await launch(t,w,h,tv,phone)
    const media=video()
    const final=tv?19:2
    const update=(remaining,state='playing',chapters=[])=>patch(page,{video:{...media,id:final,time:media.duration-remaining,state,chapters}})
    await update(12500)
    assert.equal(await page.locator('.end-invite').count(),0)
    await update(5750)
    await page.locator('.end-invite').waitFor()
    assert.equal(await page.locator('.ending').count(),0)
    await page.getByText('More to watch',{exact:true}).click()
    const small=page.getByRole('button',{name:'Watch credits',exact:true})
    await small.waitFor()
    const viewport=await small.boundingBox()
    const rect=(await sent(page,'creditsWindow')).at(-1).rect
    assert.ok(rect[2]<5000 && rect[3]<5000)
    approximate(rect[0]*w/10000,viewport.x)
    approximate(rect[1]*h/10000,viewport.y)
    assert.equal(await page.locator('.ending-choices button').count(),4)
    await shot(page,'ui-credits-'+(tv?'tv':phone?'phone':'desktop'))
    await small.click()
    await page.locator('.surface').waitFor()
    assert.equal((await sent(page,'creditsWindow')).at(-1).rect,null)
    await update(1250)
    assert.equal(await page.locator('.end-invite').count(),0)
    await update(0,'ended')
    const replay=page.locator('[data-replay]')
    await replay.waitFor()
    assert.equal(await replay.innerText(),tv?'Replay episode':'Play again')
    await shot(page,'ui-finished-'+(tv?'tv':phone?'phone':'desktop'))
    assert.equal((await sent(page,'stop')).length,0)
    assert.equal((await sent(page,'play')).length,0)
    assert.equal((await sent(page,'nextEpisode')).length,0)
    if(tv){
      await page.getByText('Restart series').click()
      assert.equal((await sent(page,'restart')).at(-1).id,1)
    }else{
      await replay.click()
      assert.equal((await sent(page,'restart')).at(-1).id,2)
    }
    await page.keyboard.press('Escape')
    assert.equal((await sent(page,'stop')).length,1)
  }
})

test('Only a marked closing chapter opens live credits, leaving after a seek and respecting the room',async t=>{
  const page=await launch(t)
  const movie={...video(),id:2,time:1459000,chapters:[[120000,'Opening credits'],[1455000,'End credits']]}
  await patch(page,{video:movie})
  await page.locator('.ending.credits').waitFor()
  await patch(page,{video:{...movie,time:137000}})
  await page.locator('.surface').waitFor()
  assert.equal((await sent(page,'creditsWindow')).at(-1).rect,null)
  await patch(page,{video:movie,party:{role:'host'}})
  assert.equal(await page.locator('.ending,.end-invite').count(),0)
  await patch(page,{video:{...movie,state:'paused'},party:{role:'off'}})
  assert.equal(await page.locator('.ending,.end-invite').count(),0)
})

test('Watch Credits dismisses the episode countdown for this title only',async t=>{
  const page=await launch(t,1280,720,true)
  await patch(page,{video:{...video(),time:1461000}})
  await page.getByText('Watch Credits',{exact:true}).click()
  assert.equal((await sent(page,'watchCredits')).at(-1).id,1)
  assert.equal(await page.locator('.next-episode.advancing').count(),0)
  await patch(page,{video:{...video(),id:13,time:1461000}})
  await page.locator('.next-episode.advancing').waitFor()
  assert.equal((await sent(page,'nextEpisode')).length,0)
})

test('Opening keeps a cached poster until first playback and never hides buffering or seek frames',async t=>{
  const page=await launch(t)
  await page.locator('.hero>.art.loaded').first().waitFor()
  const open={...video(),time:0,state:'loading'}
  await patch(page,{video:open})
  await page.locator('.opening-frame').waitFor()
  await patch(page,{video:video()})
  await page.locator('.opening-frame').waitFor({state:'detached'})
  await patch(page,{video:open})
  assert.equal(await page.locator('.opening-frame').count(),0)
})

test('Buffering replaces the pause glyph with a Netflix-style loading indicator',async t=>{
  const page=await launch(t)
  await patch(page,{video:{...video(),buffering:true,state:'playing'}})
  const loader=page.locator('.buffering-indicator')
  await loader.waitFor()
  assert.equal(await loader.getAttribute('aria-label'),'Loading')
  assert.equal(await page.locator('.center-play svg').evaluate(el=>getComputedStyle(el).visibility),'hidden')
  await patch(page,{video:{...video(),buffering:false,state:'playing'}})
  await loader.waitFor({state:'detached'})
  assert.equal(await page.locator('.center-play svg').evaluate(el=>getComputedStyle(el).visibility),'visible')
})

test('Windows can prepare a bare output on Play focus without opening media or disturbing low memory mode',async t=>{
  const page=await launch(t)
  const settings=host(false,false).settings
  const set=(key,index)=>settings[0].settings.find(x=>x.key===key).index=index
  set('previews',0)
  await patch(page,{settings})
  const requests=()=>page.evaluate(()=>window.commands.filter(c=>['play','restart','preview','prepareOutput'].includes(c.action)))
  const over=()=>page.locator('[data-start]').first().dispatchEvent('pointerover')
  await over()
  await over()
  const hints=await requests()
  assert.deepEqual(hints,[{action:'prepareOutput'}])
  set('low',1)
  await patch(page,{settings})
  await page.evaluate(()=>{window.commands=[]})
  await over()
  assert.deepEqual(await requests(),[])
  set('low',0)
  await patch(page,{settings,device:host(false,true).device})
  await over()
  assert.deepEqual(await requests(),[])
})


test('Cast on phone and TV keeps photos and names without attribution or URLs on the title page',async t=>{
  for(const [width,height,tv,phone] of [[390,844,false,true],[1920,1080,true,false]]){
    const page=await launch(t,width,height,tv,phone)
    const settings=host(tv,phone).settings
    settings[0].settings.find(s=>s.key==='online').index=1
    settings[0].settings.find(s=>s.key==='previews').index=0
    await patch(page,{settings})
    const open=page.getByRole('button',{name:phone?'Details for Last Tide':'More Info',exact:true})
    if(phone)await open.tap()
    else await open.click()
    await page.locator('.detail').waitFor()
    await patch(page,{facts:{id:1,detail:{description:'A coastal mystery.',id:'tt1234567',
      cast:'Test One, Test Two',episodes:[],portraits:[
        {index:0,name:'Test One',author:'Image creator',licence:'CC BY 4.0',
          source:'https://example.invalid/photo',terms:'https://example.invalid/terms'}
      ]}}})
    const section=page.locator('.cast-section')
    await section.scrollIntoViewIfNeeded()
    await page.waitForFunction(()=>document.querySelector('.cast-list img')?.naturalWidth>0)
    assert.equal(await section.locator('.cast-photo').count(),2)
    assert.equal(await section.locator('.cast-list li span:last-child').first().innerText(),'Test One')
    assert.equal(await section.locator('details,summary,a').count(),0)
    assert.doesNotMatch(await page.locator('.detail').textContent(),/Photo credits|Image creator|CC BY|Wikimedia|https?:\/\//)
    await patch(page,{facts:{id:1,detail:null,offline:true}})
    await section.waitFor({state:'detached'})
    await page.close()
  }
})


const richMovie={
  id:'tt1234567',year:'2025',rating:'8.5',genres:'Adventure, Drama',episodes:[],
  description:'A sailor returns to a lighthouse on the coast and finds a letter that changes the course of the voyage.',
  cast:'Mia Rivers, Rae Taylor, Alex James, Kim Young',countries:'New Zealand',directors:'Lynn King',
  writers:'Kim Patel',tags:'Emotional, Atmospheric',advisory:'Peril, brief language',maturity:'PG',
  portraits:[{index:0,name:'Mia Rivers',author:'Test',licence:'CC0',source:'Source',terms:'Terms'}]
}
async function detailFixture(page,id=4) {
  await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'online',index:1})))
  await page.locator('.scroller [data-poster="'+id+'"] .poster-face').first().click()
  await patch(page,{streams:{...streams(),id},facts:{id,detail:richMovie}})
  await page.locator('.detail-art .matched-art.loaded').waitFor()
  await page.locator('.detail.film .detail-copy h1 span').waitFor()
  await page.waitForTimeout(420)
}

test('Home and Movies expand the current card, push its neighbours and keep gutters aligned',async t=>{
  const page=await launch(t,1536,864)
  await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'online',index:1})))
  async function exercise(scope,index,proof) {
    const cards=page.locator(scope+' .poster')
    const card=cards.nth(index)
    await card.scrollIntoViewIfNeeded()
    await page.mouse.move(2,2)
    await page.waitForTimeout(380)
    const before=await card.boundingBox()
    const sibling=cards.nth(index===5?4:index+1)
    const other=await sibling.boundingBox()
    const sizes=await cards.evaluateAll(list=>list.map(el=>el.getBoundingClientRect().width))
    await card.hover()
    const id=Number(await card.getAttribute('data-poster'))
    await patch(page,{facts:{id,detail:richMovie}})
    await page.waitForTimeout(430)
    const after=await card.boundingBox()
    assert.ok(after.width>before.width*1.65)
    approximate(after.y,before.y)
    approximate(after.height,before.height)
    const moved=await sibling.boundingBox()
    const widths=await cards.evaluateAll(list=>list.map(el=>el.getBoundingClientRect().width))
    widths.forEach((width,i)=>{if(i!==index)assert.ok(Math.abs(width-sizes[i])<.5)})
    approximate(moved.height,before.height)
    approximate(moved.y,before.y)
    if(index===5){
      assert.ok(moved.x+moved.width<other.x+other.width)
      approximate(after.x-moved.x-moved.width,before.x-other.x-other.width)
    }else{
      assert.ok(moved.x>other.x)
      approximate(moved.x-after.x-after.width,other.x-before.x-before.width)
    }
    assert.ok(after.x>=0&&after.x+after.width<=1536)
    const buttons=card.locator('.poster-actions button')
    assert.equal(await buttons.count(),2)
    for(const button of await buttons.all()){
      assert.equal(await button.isVisible(),true)
      const b=await button.boundingBox()
      assert.ok(b.x>=after.x&&b.x+b.width<=after.x+after.width)
      assert.ok(b.y+b.height<=after.y+after.height)
    }
    assert.equal(await page.locator('.grid-info,.rail-preview').count(),0)
    assert.equal((await page.locator('.rail-header,.collection').allTextContents()).join('').includes(richMovie.description),false)
    if(proof)await shot(page,proof,80)
    return card.evaluate(e=>[getComputedStyle(e).transitionDuration,getComputedStyle(e).transitionTimingFunction])
  }
  const home=await exercise('.hero + .rail .scroller',0,'ui-home-actions')
  await page.locator('.top-tabs').getByText('Movies',{exact:true}).click()
  assert.deepEqual(await exercise('.grid',2,'ui-movies-grid'),home)
  await exercise('.grid',5)
  await exercise('.grid',7)
  await page.locator('.grid .poster').nth(7).getByText('Watch',{exact:true}).click()
  assert.deepEqual((await sent(page,'play')).map(m=>m.id),[9])
})

test('Short and long film pages pin left controls, align tracks and preserve artwork across actual player state changes',async t=>{
  const page=await launch(t,1536,864)
  const requested=[]
  page.on('request',req=>{if(req.url().includes('/matched/4/'))requested.push(req.url())})
  await detailFixture(page)
  const sheet=page.locator('.detail')
  const anchor=page.locator('.detail-nav')
  await sheet.evaluate(el=>Promise.all(el.getAnimations().map(a=>a.finished)))
  const controls=await anchor.boundingBox()
  const close=page.getByRole('button',{name:'Close details'})
  const corner=await close.boundingBox()
  const languages=await page.locator('.inline-languages').boundingBox()
  assert.equal(await page.getByRole('button',{name:'More Details',exact:true}).count(),0)
  const heading=await page.locator('.full-details h2').boundingBox()
  const gap=heading.y-languages.y-languages.height
  assert.ok(gap>=8&&gap<45,'Space before details was '+gap)
  await shot(page,'ui-gap-fixed',110)
  await page.mouse.move(895,448)
  await page.mouse.wheel(0,790)
  await page.waitForFunction(()=>document.querySelector('.detail').scrollTop>60)
  await page.waitForTimeout(340)
  assert.deepEqual(await anchor.boundingBox(),controls)
  assert.deepEqual(await close.boundingBox(),corner)
  await shot(page,'ui-fixed-menu',110)
  await sheet.evaluate(el=>el.scrollTop=54)
  await page.evaluate(()=>{
    const sheet=document.querySelector('.detail')
    const images=[...sheet.querySelectorAll('.matched-art,.cast-photo img')]
    window.bound={sheet,top:sheet.scrollTop,images,urls:images.map(img=>img.src)}
  })
  const probes=(await sent(page,'inspect')).length
  await page.locator('[data-detail-play]').click()
  const samples=(await sent(page,'preview')).length
  await patch(page,{video:{...video(),id:4}})
  await page.locator('.player').waitFor()
  assert.equal(await page.locator('.app[inert]').count(),1)
  assert.equal(await anchor.isVisible(),false)
  await patch(page,{video:{...video(),id:4,time:123000}})
  await patch(page,{library:{...host(false,false).library,items:items.map(i=>i.id===4?{...i,position:123000}:i)},video:null})
  await patch(page,{facts:{id:4,detail:null,pending:true}})
  await sheet.waitFor()
  assert.equal(await page.evaluate(()=>{
    const b=window.bound
    return b.images.length>=2&&b.sheet===document.querySelector('.detail')&&b.sheet.scrollTop===b.top&&
        b.images.every((img,i)=>img.isConnected&&img.naturalWidth>0&&img.src===b.urls[i])
  }),true)
  assert.deepEqual(await anchor.boundingBox(),controls)
  await patch(page,{facts:{id:4,detail:richMovie}})
  await page.waitForTimeout(1970)
  assert.equal((await sent(page,'preview')).length,samples)
  assert.equal((await sent(page,'inspect')).length,probes)
  for(const name of ['backdrop','face-0'])assert.equal(requested.filter(u=>u.endsWith('/4/'+name)).length,1)
  assert.equal(requested.filter(u=>u.endsWith('/4/logo')).length,0)
  await anchor.getByRole('button',{name:'Home',exact:true}).click()
  await page.locator('.feed').waitFor()
})

test('Audio and subtitle choices keep identical edges and heights across missing tracks, screen sizes and themes',async t=>{
  const page=await launch(t,1536,864)
  await patch(page,{device:{...host(false,false).device,subtitleFile:true}})
  await detailFixture(page)
  await page.evaluate(()=>document.documentElement.dataset.corners='Rounded')
  const cards=page.locator('.inline-languages .language-card')
  for(const [width,height] of [[1536,864],[1280,720],[960,540],[794,398],[390,844],[320,650]]){
    await page.setViewportSize({width,height})
    await page.mouse.move(2,2)
    await page.waitForTimeout(380)
    for(const change of [{},{subtitles:[]},{audio:[]},{audio:[],subtitles:[]}]){
      await patch(page,{streams:{...streams(),id:4,...change}})
      const bar=await page.locator('.inline-languages').boundingBox()
      const actions=await page.locator('.detail-actions').boundingBox()
      assert.equal(await page.locator('.detail-copy>.progress').count(),1)
      approximate(bar.x,actions.x);approximate(bar.width,actions.width)
      const [audio,subs]=await Promise.all([cards.first().boundingBox(),cards.last().boundingBox()])
      const play=await page.locator('[data-detail-play]').boundingBox()
      approximate(play.x,audio.x)
      const reactions=await page.locator('.title-reactions').boundingBox()
      assert.ok(play.width>=96&&play.width<=205&&play.width<bar.width*.53,JSON.stringify({width,play,bar}))
      const limit=width>height?width:subs.x+subs.width
      assert.ok(play.x+play.width<reactions.x && reactions.x+reactions.width<=limit+1,JSON.stringify({width,play,reactions,limit}))
      approximate(play.y+play.height/2,reactions.y+reactions.height/2)
      approximate(audio.width,subs.width);approximate(audio.height,subs.height)
      approximate(audio.y,subs.y)
      assert.ok(audio.x+audio.width<subs.x&&subs.x+subs.width<=width)
      const fit=await cards.evaluateAll(list=>list.every(el=>el.scrollWidth<=el.clientWidth+1))
      assert.equal(fit,true,'language choices overflowed at '+width)
      if(width===1536&&change.subtitles&&!change.audio){
        await cards.last().getByText('Add subtitle file').waitFor()
        await shot(page,'ui-audio-only',130)
        await cards.last().click()
        await page.locator('.language-popup').getByText('Add subtitle file').click()
        assert.equal((await sent(page,'titleSubtitle')).at(-1).id,4)
        await page.keyboard.press('Escape')
      }
    }
  }
  assert.equal((await sent(page,'play')).length,0)
})

test('A cancelled poster load recovers on refocus without blanking unrelated library cards',async t=>{
  const page=await launch(t)
  const main=page.locator('.hero .matched-art.loaded')
  const card=page.locator('.scroller [data-poster="2"] .matched-art').first()
  await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'online',index:1})))
  await patch(page,{facts:{id:1,detail:richMovie}})
  await main.waitFor()
  const original=await main.getAttribute('src')
  let attempts=0
  await page.route('**/matched/2/poster',route=>{
    if(++attempts===1)return route.fulfill({status:404,body:''})
    return route.fallback()
  })
  const facts={id:2,detail:{...richMovie,id:'tt1234568'}}
  await patch(page,{facts})
  await page.waitForFunction(()=>document.querySelector('[data-poster="2"] .matched-art')?.hidden)
  await patch(page,{facts:{id:3,detail:null,pending:true}})
  await patch(page,{facts})
  await card.waitFor()
  await page.waitForFunction(()=>document.querySelector('[data-poster="2"] .matched-art')?.naturalWidth>0)
  assert.equal(attempts,2)
  await patch(page,{facts:{id:2,detail:null,pending:false}})
  assert.equal(await main.getAttribute('src'),original)
  await patch(page,{facts:{id:1,detail:null,offline:true}})
  assert.equal(await page.locator('.matched-art').count(),0)
})


test('Phone landscape playback and early Back keep the original portrait without refetching or autoplay',async t=>{
  const page=await launch(t,390,844,false,true)
  const requests=[]
  page.on('request',r=>{if(r.url().includes('/matched/4/'))requests.push(r.url())})
  await detailFixture(page)
  const art=page.locator('.detail-art .matched-art.loaded')
  const src=await art.getAttribute('src')
  assert.equal(await art.getAttribute('data-file'),'./matched/4/poster')
  await page.locator('[data-detail-play]').click()
  const before=(await sent(page,'preview')).length
  await patch(page,{video:{...video(),id:4}})
  await page.setViewportSize({width:844,height:390})
  await page.waitForTimeout(310)
  assert.equal(await art.getAttribute('src'),src)
  await patch(page,{video:null})
  // A slower phone can deliver its final configuration well after Back.
  await page.waitForTimeout(520)
  await page.setViewportSize({width:390,height:844})
  await page.waitForTimeout(1840)
  assert.equal(await art.getAttribute('src'),src)
  assert.equal(requests.filter(s=>s.endsWith('/4/backdrop')).length,0)
  assert.equal(requests.filter(s=>s.endsWith('/4/poster')).length,1)
  assert.equal((await sent(page,'preview')).length,before)
  await shot(page,'ui-phone-return',90)
})

test('Returning to Home preserves the viewed horizontal shelf, position, progress and poster',async t=>{
  const page=await launch(t,1280,720)
  const rail=page.locator('[data-rail=Local] .scroller')
  await page.getByRole('button',{name:'More titles',exact:true}).first().click()
  await page.waitForTimeout(690)
  const left=await rail.evaluate(el=>el.scrollLeft)
  assert.ok(left>0)
  const tile=rail.locator('[data-poster="10"] .poster-face')
  await tile.locator('img.loaded').first().waitFor()
  await tile.evaluate(button=>{
    const image=button.querySelector('img.loaded')
    window.savedCover={image,src:image.src,decodes:0}
    image.addEventListener('load',()=>window.savedCover.decodes++)
  })
  let newRequests=0
  page.on('request',r=>{if(r.url().endsWith('/art/10/card'))newRequests++})
  await tile.click()
  await page.locator('[data-detail-play]').click()
  await patch(page,{video:{...video(),id:10}})
  await page.locator('.player').waitFor()
  await patch(page,{video:null,library:{...host(false,false).library,items:items.map(i=>i.id===10?{...i,position:243000}:i)}})
  await page.getByRole('button',{name:'Close details'}).click()
  await rail.waitFor()
  await tile.locator('img.loaded').first().waitFor()
  assert.doesNotMatch(await tile.innerText(),/4:03/)
  approximate(await rail.evaluate(el=>el.scrollLeft),left)
  assert.deepEqual(await tile.evaluate(button=>{
    const image=button.querySelector('img.loaded')
    return [image===window.savedCover.image,image.src===window.savedCover.src,window.savedCover.decodes]
  }),[true,true,0])
  assert.equal(newRequests,0)
})


test('Audio and Subtitles each open only their own list on desktop, phone and TV',async t=>{
  for(const [width,height,tv,phone] of [[1536,864,false,false],[390,844,false,true],[1280,720,true,false]]){
    const page=await launch(t,width,height,tv,phone)
    await patch(page,{device:{...host(tv,phone).device,subtitleFile:true}})
    await page.locator('.scroller [data-poster="2"] .poster-face').first().click()
    await patch(page,{streams:{...streams(),id:2}})
    const audio=page.locator('[data-track-card=audio]')
    const subs=page.locator('[data-track-card=subtitles]')
    await audio.click()
    const menu=page.getByRole('dialog',{name:'Audio',exact:true})
    await menu.waitFor()
    await menu.getByText('Tamil 5.1 (640kbps)',{exact:true}).click()
    assert.equal(await menu.locator('.language-tabs button,[data-kind=subtitles]').count(),0)
    assert.doesNotMatch(await menu.innerText(),/Subtitles|subtitle file|English \[CC\]|\bOff\b/i)
    await shot(page,'ui-only-audio-'+width,270)
    await menu.getByRole('button',{name:'Close Audio'}).click()
    await subs.click()
    const captions=page.getByRole('dialog',{name:'Subtitles',exact:true})
    await captions.waitFor()
    assert.equal(await captions.locator('.language-tabs button,[data-kind=audio]').count(),0)
    assert.doesNotMatch(await captions.innerText(),/Audio|kbps|5\.1/i)
    await captions.getByText('English [CC]',{exact:true}).click()
    await captions.getByRole('button',{name:'Add subtitle file'}).waitFor()
    await shot(page,'ui-only-subtitles-'+width,270)
    await page.keyboard.press('Escape')
    assert.deepEqual((await sent(page,'preferTrack')).map(m=>[m.id,m.kind,m.track]),[[2,'audio',1],[2,'subtitles',1]])
    for(const action of ['play','restart','preview'])assert.equal((await sent(page,action)).length,0)
    await page.close()
  }
})

test('A late audio probe cannot switch to subtitle choices and an empty subtitle list offers file import',async t=>{
  const page=await launch(t,1280,720)
  await patch(page,{device:{...host(false,false).device,subtitleFile:true}})
  await page.locator('.scroller [data-poster="2"] .poster-face').first().click()
  await page.locator('[data-track-card=audio]').click()
  const popup=page.locator('.language-popup')
  await popup.getByText('Reading audio…').waitFor()
  await patch(page,{streams:{...streams(),id:2,audio:[]}})
  await popup.getByText('Check again').waitFor()
  assert.doesNotMatch(await popup.innerText(),/subtitles|English \[CC\]|Add subtitle file/i)
  await page.keyboard.press('Escape')
  await patch(page,{streams:{...streams(),id:2,subtitles:[]}})
  await page.locator('[data-track-card=subtitles]').click()
  await popup.getByText('Add subtitle file').click()
  assert.doesNotMatch(await popup.innerText(),/Tamil|kbps|Audio/)
  assert.equal((await sent(page,'titleSubtitle')).at(-1).id,2)
  assert.equal((await sent(page,'play')).length,0)
})


test('Only the landscape player shows both live track lists side by side, then Back restores the separate cards',async t=>{
  for(const [w,h,tv,phone] of [[1536,864,false,false],[844,390,false,true],[1280,720,true,false]]){
    const page=await launch(t,w,h,tv,phone)
    await page.locator('[data-rail=Local] [data-poster="2"] .poster-face').first().click()
    await patch(page,{streams:{...streams(),id:2}})
    await page.locator('[data-track-card=audio]').click()
    const popup=page.locator('.language-popup')
    assert.equal(await popup.locator('.language-column').count(),1)
    await page.locator('.track-close').click()
    await page.locator('[data-detail-play]').click()
    await patch(page,{video:{...video(),id:2}})
    await page.locator('.cinema-bar [aria-label="Audio & Subtitles"]').click()
    await popup.locator('[data-kind=audio]').waitFor()
    await popup.locator('[data-kind=subtitles]').waitFor()
    await page.waitForTimeout(290)
    const a=await popup.locator('[data-kind=audio]').boundingBox()
    const s=await popup.locator('[data-kind=subtitles]').boundingBox()
    const bounds=await popup.boundingBox()
    assert.ok(a.x+a.width<=s.x+1&&s.x+s.width<=w)
    approximate(a.y,s.y)
    assert.ok(bounds.x>=0&&bounds.y>=0&&bounds.x+bounds.width<=w&&bounds.y+bounds.height<=h)
    assert.equal(await popup.locator('.language-tabs').isVisible(),false)
    await shot(page,'ui-live-pair-'+w,80)
    await popup.locator('[data-kind=audio] [data-track="2"]').click()
    await popup.locator('[data-kind=subtitles] [data-track="-1"]').click()
    assert.deepEqual((await sent(page,'track')).map(c=>[c.kind,c.id]),[['audio',2],['subtitles',-1]])
    assert.equal((await sent(page,'preferTrack')).length,0)
    await popup.locator('.track-close').click()
    await patch(page,{video:null})
    await page.locator('[data-track-card=subtitles]').click()
    assert.equal(await popup.locator('[data-kind=audio]').count(),0)
    assert.equal(await popup.locator('[data-kind=subtitles]').count(),1)
    await page.close()
  }
})

test('Local search ranks grouped titles, preserves non-Latin marks and restores the selected result',async t=>{
  const page=await launch(t)
  const names=['Last Tide','A Rainy Day','Rain','Rain-Forest','Café du Sud','தமிழ்','தமழ']
  await patch(page,{library:{items:items.map((item,i)=>({...item,title:names[i]??item.title})),rows,shelves}})
  await page.keyboard.press('Control+f')
  const query=page.locator('.query')
  const results=page.locator('.grid .poster-copy strong')
  await query.fill('rain')
  assert.deepEqual(await results.allTextContents(),['Rain','Rain-Forest','A Rainy Day'])
  await query.fill('rainforest')
  assert.deepEqual(await results.allTextContents(),['Rain-Forest'])
  await query.fill('sud cafe')
  assert.deepEqual(await results.allTextContents(),['Café du Sud'])
  await query.fill('தமிழ்')
  assert.deepEqual(await results.allTextContents(),['தமிழ்'])
  await query.fill('tide')
  assert.deepEqual(await results.allTextContents(),['Last Tide'])
  await query.press('Enter')
  await page.locator('.grid .poster-face:focus').waitFor()
  await page.keyboard.press('Enter')
  await page.locator('.detail').waitFor()
  await page.keyboard.press('Escape')
  await page.locator('.grid .poster-face:focus').waitFor()
  await page.keyboard.press('Control+f')
  assert.equal(await query.inputValue(),'tide')
  assert.deepEqual(await query.evaluate(e=>[e.selectionStart,e.selectionEnd]),[0,4])
  assert.equal((await sent(page,'play')).length,0)
})

test('Continue Watching stays on Home and resumes the same local title',async t=>{
  const page=await launch(t)
  const rail=page.locator('[data-rail="Continue Watching"]')
  const face=rail.locator('[data-poster="4"] .poster-face')
  await face.scrollIntoViewIfNeeded()
  await face.focus()
  await page.keyboard.press('Tab')
  await face.focus()
  await page.keyboard.press('Enter')
  await page.locator('.detail').waitFor()
  await page.keyboard.press('Escape')
  await rail.locator('[data-poster="4"] .poster-face:focus').waitFor()
  assert.equal(await rail.getByText('See all',{exact:true}).count(),0)
  const card=rail.locator('[data-poster="4"]')
  await card.hover()
  await card.getByRole('button',{name:'Resume Detour'}).evaluate(button=>button.click())
  await page.waitForFunction(()=>window.commands.some(v=>v.action==='play'))
  assert.deepEqual((await sent(page,'play')).map(v=>v.id),[4])
})

test('TV remembers the last horizontal position independently for each shelf',async t=>{
  const page=await launch(t,1280,720,true)
  await page.keyboard.press('ArrowDown')
  await page.locator('[data-deck]:focus').waitFor()
  // TV Home shows the episode's runtime. Elapsed time belongs to History.
  assert.match(await page.locator('.deck-meta b').textContent(),/25 min$/)
  assert.doesNotMatch(await page.locator('.deck-meta b').textContent(),/left/)
  assert.equal(await page.locator('.deck-focus .progress').count(),0)
  await page.keyboard.press('ArrowRight')
  await page.keyboard.press('ArrowDown')
  assert.doesNotMatch(await page.locator('.deck-meta b').textContent(),/left/)
  assert.equal(await page.locator('.deck-focus .progress').count(),0)
  assert.equal(await page.locator('.deck-focus h1').textContent(),'Last Tide')
  await page.keyboard.press('ArrowRight')
  await page.keyboard.press('ArrowRight')
  await page.keyboard.press('ArrowUp')
  assert.equal(await page.locator('.deck-focus h1').textContent(),'Detour')
  await page.keyboard.press('ArrowDown')
  assert.equal(await page.locator('.deck-focus h1').textContent(),'Night Train')
})

test('Playlists save local IDs in order, move, copy, shuffle and clear without touching files',async t=>{
  const page=await launch(t)
  const queue={id:0,title:'Play queue',ids:[1,2,3],looping:false}
  await patch(page,{playlists:[queue]})
  await page.keyboard.press('Control+p')
  const lists=page.locator('.playlists')
  const click=name=>lists.getByRole('button',{name,exact:true}).click()
  async function edited(change,selected=0){
    const msg=(await sent(page,'editPlaylist')).at(-1)
    assert.deepEqual(msg.change,change)
    await patch(page,{playlists:[queue,...selected?[{...change,id:selected}]:[]],listResult:{request:msg.value,selected}})
    await page.locator('.playlists[aria-busy=false]').waitFor()
  }
  await click('Move Night Train up')
  queue.ids=[1,3,2];await edited({op:'save',...queue})
  await click('Repeat playlist')
  queue.looping=true;await edited({op:'save',...queue})
  await click('Shuffle remaining')
  const shuffled=(await sent(page,'editPlaylist')).at(-1).change.ids
  assert.notDeepEqual(shuffled,queue.ids)
  assert.deepEqual(shuffled.slice().sort(),[1,2,3])
  queue.ids=shuffled;await edited({op:'save',...queue})
  await click('Add from library')
  await lists.getByRole('searchbox').fill('Detour')
  await click('Add Detour')
  queue.ids.push(4);await edited({op:'save',...queue})
  await page.keyboard.press('Escape')
  assert.equal(await lists.locator('.q-row').count(),4)
  await click('Save a copy')
  await lists.getByRole('textbox').fill('விடுமுறை')
  await lists.getByRole('textbox').press('Enter')
  await edited({op:'save',title:'விடுமுறை',ids:queue.ids,looping:true},7)
  await shot(page,'ui-playlist')
  await click('Clear list')
  await click('Cancel')
  await click('Play all')
  assert.deepEqual(await sent(page,'playList'),[{action:'playList',id:queue.ids[0],origin:0,list:7}])
  assert.equal((await sent(page,'forget')).length,0)
  assert.equal((await sent(page,'play')).length,0)
})

test('Playlist traversal is opt in and leaves normal episode order, guest sessions and Moments alone',async t=>{
  const page=await launch(t,884,414,false,true)
  const lists=[{id:0,title:'Play queue',ids:[2,1,4],looping:false}]
  await patch(page,{video:video(),playlists:lists})
  await page.getByRole('button',{name:'Next episode',exact:true}).waitFor()
  await page.getByRole('button',{name:'Playback info'}).click()
  await page.getByRole('button',{name:'Controls',exact:true}).click()
  await page.getByRole('button',{name:'Playlists',exact:true}).click()
  await page.getByRole('button',{name:'Play from here'}).click()
  assert.deepEqual((await sent(page,'playList')).at(-1),{action:'playList',id:1,origin:1,list:0})
  await patch(page,{video:{...video(),listId:0}})
  assert.equal(await page.getByRole('button',{name:'Next video',exact:true}).count(),0)
  await page.keyboard.press('p')
  assert.equal((await sent(page,'playList')).at(-1).id,2)
  await page.keyboard.press('n')
  assert.deepEqual((await sent(page,'nextEpisode')).at(-1),{action:'nextEpisode',id:1})
  await page.keyboard.press('Control+p')
  await page.getByRole('button',{name:'Leave list'}).click()
  assert.equal((await sent(page,'stopList')).at(-1).id,1)
  await patch(page,{video:video(),party:{role:'guest'}})
  await page.keyboard.press('Control+p')
  assert.equal(await page.locator('.playlists').count(),0)
  await page.keyboard.press('n')
  assert.equal((await sent(page,'nextEpisode')).length,1)
})

test('Playing from a repeated custom list does not present episode controls for a queue',async t=>{
  const page=await launch(t)
  const v={...video(),id:4,listId:2,time:1463000}
  const lists=[{id:2,title:'Rain',ids:[1,4],looping:true}]
  await patch(page,{video:v,playlists:lists})
  await page.locator('.player').waitFor()
  assert.equal(await page.locator('.next-episode').count(),0)
  await patch(page,{playlists:[{...lists[0],looping:false}]})
  await page.locator('.next-episode').waitFor({state:'detached'})
  await patch(page,{video:{...v,state:'ended'}})
  await page.getByRole('button',{name:'Play again',exact:true}).waitFor()
  assert.equal((await sent(page,'nextEpisode')).length,0)
})

test('Removing from Continue Watching keeps resume and files intact and can be reversed',async t=>{
  const page=await launch(t)
  const card=page.locator('[data-rail="Continue Watching"] [data-poster="4"]')
  await card.scrollIntoViewIfNeeded()
  await card.hover()
  await card.getByRole('button',{name:'Remove Detour from Continue Watching'}).click()
  const updated=items.map(v=>v.id===4?{...v,hidden:true}:v)
  await patch(page,{library:{items:updated,rows,shelves:[{title:'Continue Watching',rows:[0]},...shelves.slice(1)]}})
  await card.waitFor({state:'detached'})
  await page.locator('[data-rail="Local"] [data-poster="4"] .poster-face').click()
  await page.locator('.detail-actions').getByRole('button',{name:'Resume'}).waitFor()
  assert.equal(await page.locator('.detail-actions .secondary').count(),0)
  await openTitleOptions(page)
  await page.getByRole('button',{name:'Restore to Continue Watching'}).click()
  assert.deepEqual((await sent(page,'watching')).map(v=>[v.id,v.hidden]),[[4,true],[4,false]])
  for(const cmd of ['save','forget','play','restart'])assert.equal((await sent(page,cmd)).length,0)
})

// Real native snapshots sort rows by recent play and renumber the indices in
// every row and shelf. A fixed-order progress patch cannot detect this bug.
function recentSnapshot(id){
  const group=rows.find(row=>row.entries.some(i=>items[i].id===id))
  const before=items.find(v=>v.id===id)
  const fresh=[{...before,position:243000},...items.filter(v=>v.id!==id)]
  const index=i=>fresh.findIndex(v=>v.id===items[i].id)
  const order=[group,...rows.filter(r=>r!==group)]
  const mapped=order.map(r=>({entries:r.entries.map(index),current:r===group?0:index(r.current)}))
  const lists=shelves.map(shelf=>{
    const indices=shelf.rows.map(i=>order.indexOf(rows[i]))
    return {title:shelf.title,rows:shelf.title==='Continue Watching'?[0,...indices.filter(i=>i!==0)]:indices}
  })
  return {items:fresh,rows:mapped,shelves:lists}
}

test('Home keeps the original poster and hero across real host reorder and split Android refresh',async t=>{
  for(const mobile of [false,true]){
    const page=mobile?await launch(t,390,844,false,true):await launch(t)
    const rail=page.locator('[data-rail=Local] .scroller')
    const tile=rail.locator('[data-poster="10"] .poster-face')
    const sequence=()=>rail.locator('[data-poster]').evaluateAll(nodes=>nodes.map(n=>n.dataset.poster))
    const initial=await sequence()
    await tile.scrollIntoViewIfNeeded()
    await tile.locator('img.loaded').first().waitFor()
    await page.waitForTimeout(480)
    const left=await rail.evaluate(el=>el.scrollLeft)
    assert.ok(left>0)
    let requests=0
    page.on('request',r=>{if(r.url().endsWith('/art/10/card'))requests++})
    await tile.click()
    await page.locator('[data-detail-play]').click()
    await patch(page,{video:{...video(),id:10}})
    await page.locator('.player').waitFor()
    if(mobile){
      await patch(page,{video:null})
      await page.locator('.app:not([inert]) .detail').waitFor()
      await patch(page,{library:recentSnapshot(10)})
    }else await patch(page,{library:recentSnapshot(10),video:null})
    await page.getByRole('button',{name:'Close details'}).click()
    await tile.locator('img.loaded').first().waitFor()
    assert.deepEqual(await sequence(),initial)
    assert.equal(await page.locator('.hero').getAttribute('aria-label'),'Last Tide')
    assert.equal(await page.locator('[data-rail="Continue Watching"] .poster').first().getAttribute('data-poster'),'10')
    assert.doesNotMatch(await tile.innerText(),/4:03/)
    approximate(await rail.evaluate(el=>el.scrollLeft),left)
    assert.equal(requests,0)
  }
})

test('Movies and Shows expose their own primary genres and Local, including streams',async t=>{
  for(const [tv,phone] of [[false,false],[true,false],[false,true]]){
    const initial=structuredClone(host(tv,phone))
    initial.settings[0].settings.find(s=>s.key==='online').index=1
    initial.settings[0].settings.push({key:'genreRows',label:'Group by genre',values:['Off','On'],index:1})
    initial.library.items[3].stream=true
    initial.library.matches=[
      {id:1,imdb:'tt1000001',genres:'Drama, Crime',poster:true},
      {id:2,imdb:'tt1000002',genres:'Mystery',poster:true},
      {id:4,imdb:'tt1000004',genres:'Action, Drama',poster:true}
    ]
    const page=await launch(t,phone?390:1280,phone?844:720,tv,phone,initial)
    const tab=label=>page.locator(phone?'.filters:visible':'.top-tabs').getByText(label,{exact:true}).first().click()
    await tab('Movies')
    const filters=page.getByRole('group',{name:'Movies genres'})
    await filters.waitFor()
    assert.deepEqual(await filters.getByRole('button').allTextContents(),['All','Action','Mystery','Local'])
    await shot(page,'movie-genres-'+(phone?'phone':tv?'tv':'windows'),280)
    await filters.getByText('Action',{exact:true}).click()
    assert.equal(await page.locator('.grid [data-poster]').count(),1)
    assert.equal(await page.locator('.grid [data-poster="4"] .stream-mark').count(),1)
    await filters.getByText('Local',{exact:true}).click()
    assert.equal(await page.locator('.grid [data-poster="4"]').count(),0)
    await tab('Shows')
    await page.getByRole('group',{name:'Shows genres'}).getByText('Drama',{exact:true}).waitFor()
    assert.equal(await page.locator('.grid [data-poster]').count(),1)
    await page.close()
  }
})

test('Movies and Shows keep the same posters while elapsed time stays in watch history',async t=>{
  const page=await launch(t)
  await page.locator('.top-tabs').getByText('Movies',{exact:true}).click()
  const sequence=()=>page.locator('.grid [data-poster]').evaluateAll(nodes=>nodes.map(n=>n.dataset.poster))
  const initial=await sequence()
  const film=page.locator('.grid [data-poster="10"]')
  await film.hover()
  await film.getByRole('button',{name:'Watch The Eight'}).click()
  await film.evaluate(e=>{window.beforeMovie=e})
  await patch(page,{video:{...video(),id:10}})
  await page.locator('.player').waitFor()
  await patch(page,{library:recentSnapshot(10)})
  await patch(page,{video:null})
  await film.waitFor()
  assert.deepEqual(await sequence(),initial)
  assert.ok(await film.evaluate(e=>window.beforeMovie===e))
  assert.doesNotMatch(await film.innerText(),/4:03/)
  await page.locator('.top-tabs').getByText('Shows',{exact:true}).click()
  const show=page.locator('.grid .poster').first()
  await show.locator('img.loaded').first().waitFor()
  await show.evaluate(e=>{window.beforeShow=e.querySelector('img.loaded')})
  await patch(page,{video:{...video(),id:13}})
  await page.locator('.player').waitFor()
  await patch(page,{video:null,library:recentSnapshot(13)})
  await page.locator('.grid [data-poster="13"]').waitFor()
  assert.ok(await show.evaluate(e=>e.querySelector('img.loaded')===window.beforeShow))
  assert.doesNotMatch(await show.innerText(),/4:03/)
  await page.locator('.top-tabs').getByText('Home',{exact:true}).click()
  assert.match(await page.locator('[data-rail="Continue Watching"] [data-poster="13"]').innerText(),/S1 E2.*4:03/)
})

test('A removed poster disappears and newly imported same-name films stay separate',async t=>{
  const page=await launch(t)
  const library={items:[items[1],items[2],{...items[1],id:77}],rows:[0,1,2].map(i=>({current:i,entries:[i]})),shelves:[]}
  await patch(page,{library})
  await page.locator('.top-tabs').getByText('Movies',{exact:true}).click()
  const sequence=()=>page.locator('.grid [data-poster]').evaluateAll(nodes=>nodes.map(n=>n.dataset.poster))
  assert.deepEqual(await sequence(),['2','3','77'])
  await patch(page,{library:{...library,items:[{...items[1],id:78},library.items[2],library.items[0]]}})
  await page.locator('.grid [data-poster="78"]').waitFor()
  assert.deepEqual(await sequence(),['2','77','78'])
})

test('TV focus follows the selected title when Continue Watching reorders after playback',async t=>{
  const page=await launch(t,1280,720,true)
  await page.keyboard.press('ArrowDown')
  await page.locator('[data-deck]:focus').waitFor()
  await page.keyboard.press('ArrowRight')
  await page.locator('[data-deck]:focus').waitFor()
  assert.equal(await page.locator('.deck-focus h1').textContent(),'Detour')
  assert.equal(await page.locator('[data-deck]:focus').evaluate(node=>getComputedStyle(node).outlineStyle),'none')
  await page.keyboard.press('Enter')
  await page.locator('[data-detail-play]:focus').waitFor()
  await page.keyboard.press('Enter')
  await patch(page,{video:{...video(),id:4}})
  await page.locator('.player').waitFor()
  await patch(page,{video:null})
  await page.locator('.app:not([inert]) .detail').waitFor()
  await patch(page,{library:recentSnapshot(4)})
  await page.keyboard.press('Escape')
  await page.locator('[data-deck]:focus').waitFor()
  assert.equal(await page.locator('.deck-focus h1').textContent(),'Detour')
  await page.keyboard.press('ArrowDown')
  await page.keyboard.press('ArrowUp')
  assert.equal(await page.locator('.deck-focus h1').textContent(),'Detour')
  await page.keyboard.press('ArrowRight')
  assert.equal(await page.locator('.deck-focus h1').textContent(),'Last Tide')
})

test('Local audio stays out of Movies and never starts preview or movie lookup',async t=>{
  const page=await launch(t)
  const audio=items.map(v=>v.id===2?{...v,audioOnly:true,title:'Waves'}:v)
  const groups=host(false,false).settings
  groups[0].settings.find(s=>s.key==='online').index=1
  await patch(page,{library:{items:audio,rows,shelves:[...shelves,{title:'Audio',rows:[1]}]},settings:groups})
  const card=page.locator('[data-rail=Audio] .poster-face')
  await card.scrollIntoViewIfNeeded()
  await card.click()
  await page.locator('.detail').waitFor()
  await page.waitForTimeout(2500)
  assert.equal((await sent(page,'facts')).filter(m=>m.id===2).length,0)
  assert.equal((await sent(page,'preview')).filter(m=>m.id===2).length,0)
  await page.locator('[data-detail-play]').click()
  await patch(page,{video:{...video(),id:2,width:0,height:0}})
  await page.locator('.listening').waitFor()
  assert.equal(await page.locator('.listening h1').textContent(),'Waves')
  assert.equal(await page.getByRole('button',{name:'Close audio'}).count(),1)
  assert.equal(await page.getByRole('button',{name:'Picture-in-picture'}).count(),0)
  await page.keyboard.press('s')
  assert.equal(await page.getByRole('dialog',{name:'Subtitles'}).count(),0)
  await page.keyboard.press('v')
  assert.equal((await sent(page,'track')).length,0)
  await page.getByRole('button',{name:'Audio',exact:true}).click()
  await page.getByRole('dialog',{name:'Audio'}).waitFor()
  await patch(page,{video:null})
  await page.getByRole('button',{name:'Close details'}).click()
  await page.locator('.top-tabs').getByText('Movies',{exact:true}).click()
  assert.equal(await page.locator('.grid [data-poster="2"]').count(),0)
})

test('Custom speed, sleep timer and two cue adjustments use the media clock on phone and desktop',async t=>{
  for(const phone of [true,false]){
    const page=await launch(t,phone?844:1280,phone?390:720,false,phone)
    const playback=video()
    await patch(page,{video:playback})
    await page.getByRole('button',{name:'Playback speed',exact:true}).click()
    const slider=page.getByRole('slider',{name:'Custom playback speed'})
    assert.equal(await slider.getAttribute('min'),'0.25')
    assert.equal(await slider.getAttribute('max'),'3')
    assert.deepEqual(await page.locator('.rate-stops button').allTextContents(),['0.25×','1×','2×','3×'])
    await shot(page,'speed-'+(phone?'mobile':'desktop'),210)
    await slider.press('ArrowRight')
    assert.equal((await sent(page,'rate')).at(-1).value,1.05)
    await page.getByRole('button',{name:'1×',exact:true}).click()
    assert.equal((await sent(page,'rate')).at(-1).value,1)
    await page.keyboard.press('i')
    await page.getByRole('button',{name:'Controls',exact:true}).click()
    await page.getByRole('button',{name:'Sleep timer',exact:true}).click()
    const minutes=page.getByRole('textbox',{name:'Custom minutes'})
    await minutes.fill('181')
    assert.equal(await page.getByRole('button',{name:'Set timer'}).isDisabled(),true)
    await minutes.fill('42')
    await minutes.press('Enter')
    assert.deepEqual((await sent(page,'sleep')).at(-1),{action:'sleep',id:1,value:42})
    for(const audio of [true,false]){
      await page.keyboard.press(audio?'a':'s')
      await page.locator('summary').click()
      await page.getByRole('button',{name:audio?'Hear sound':'Hear speech'}).click()
      // Two cues inside a single UI poll interval. Only the native reply
      // should affect the correction, never the identical stale UI time.
      const first=(await sent(page,'cue')).at(-1)
      await patch(page,{cue:{request:first.value,id:first.id,stamp:[12000,1]}})
      await page.getByRole('button',{name:audio?'See action':'See text'}).click()
      const second=(await sent(page,'cue')).at(-1)
      assert.ok(second.value>first.value)
      await patch(page,{cue:{request:second.value,id:second.id,stamp:[12121,1]}})
      assert.equal((await sent(page,audio?'audioDelay':'delay')).at(-1).value,audio?121:-121)
      await page.keyboard.press('Escape')
    }
    assert.equal((await sent(page,'pause')).length,0)
  }
})

test('Track, chapter and seek shortcuts filter unsupported tracks without changing the room clock',async t=>{
  const page=await launch(t)
  const status=video()
  status.audio.splice(1,0,{name:'Missing',id:8,selected:false,unsupported:true})
  status.chapters.push([350000,'Next'])
  await patch(page,{video:status})
  await page.locator('.player').waitFor()
  for(const k of ['Shift+b','v','Shift+v','PageDown','PageUp','Shift+ArrowRight','Control+ArrowLeft','Home'])await page.keyboard.press(k)
  assert.deepEqual((await sent(page,'track')).map(v=>[v.kind,v.id]),[['audio',2],['subtitles',-1],['subtitles',-1]])
  assert.deepEqual((await sent(page,'seek')).map(v=>v.value),[350000,240000,0])
  assert.deepEqual((await sent(page,'seekBy')).map(v=>v.value),[3000,-60000])
  await patch(page,{party:{role:'guest'}})
  for(const k of ['PageDown','n','p','Home','Control+ArrowLeft'])await page.keyboard.press(k)
  assert.equal((await sent(page,'seek')).length,3)
  assert.equal((await sent(page,'seekBy')).length,2)
  assert.equal((await sent(page,'nextEpisode')).length,0)
})

async function openEqualizer(t,w,h,tv=false,phone=false){
  const page=await launch(t,w,h,tv,phone)
  const {settings}=host(tv,phone)
  const gains=['0 dB','−12 dB','−9 dB','−6 dB','−3 dB','+3 dB','+6 dB','+9 dB','+12 dB']
  settings.push(
    {name:'Appearance',settings:[{key:'theme',label:'Theme',index:phone?1:0,values:['Dark','Light','OLED Black','Monochrome','System']}]},
    {name:'Audio',settings:[{key:'eq',label:'Equalizer',index:0,values:['Off','Dialogue','More bass','Clear highs','Night','Custom']}]},
    {name:'Graphic equalizer',settings:[
      {key:'eqPreamp',label:'Preamp',index:0,values:gains},
      ...[31,62,125,250,500,1000,2000,4000,8000,16000].map(hz=>({key:'eq'+hz,label:hz>=1000?hz/1000+' kHz':hz+' Hz',index:0,values:gains}))
    ]}
  )
  await page.evaluate(groups=>{
    const base=window.OpenPlayer.postMessage
    const controls=groups.flatMap(g=>g.settings)
    window.OpenPlayer.postMessage=raw=>{
      const cmd=JSON.parse(raw)
      if(cmd.action!=='setting')return base(raw)
      window.commands.push(cmd)
      const s=controls.find(s=>s.key===cmd.key)
      if(s){
        s.index=cmd.index
        if(s.key.startsWith('eq')&&s.key!=='eq')controls.find(s=>s.key==='eq').index=5
        window.playerEvent({settings:structuredClone(groups)})
      }
    }
    window.playerEvent({settings:structuredClone(groups)})
  },settings)
  await page.locator((phone?'.bottom-bar':'.navbar')+' [aria-label=Settings]').click()
  await page.locator('[aria-label="Search settings"]').fill('graphic equalizer')
  await page.locator('[data-setting=eq]').click()
  await page.locator('.eq-editor').waitFor()
  assert.equal(await page.locator('.eq-editor [type=range]').count(),11)
  assert.ok(await page.locator('.panel-content').evaluate(el=>el.scrollWidth<=el.clientWidth+1))
  return page
}

test('Equalizer changes dB levels, preserves Custom, resets to Off and keeps individual settings searchable',async t=>{
  const page=await openEqualizer(t,1280,720)
  const editor=page.locator('.eq-editor')
  const band=editor.getByRole('slider',{name:'1 kHz',exact:true})
  const preamp=editor.getByRole('slider',{name:'Preamp'})
  const button=name=>editor.getByRole('button',{name,exact:true})
  assert.ok(await button('Reset').isDisabled())
  await band.press('ArrowUp')
  assert.equal(await band.inputValue(),'3')
  assert.equal(await band.getAttribute('aria-valuetext'),'+3 dB')
  assert.deepEqual((await sent(page,'setting')).at(-1),{action:'setting',key:'eq1000',index:5})
  assert.equal(await button('Custom').getAttribute('aria-pressed'),'true')
  await preamp.press('ArrowLeft')
  assert.equal(await preamp.getAttribute('aria-valuetext'),'−3 dB')
  assert.deepEqual((await sent(page,'setting')).at(-1),{action:'setting',key:'eqPreamp',index:4})
  await button('More bass').click()
  assert.equal(await button('More bass').getAttribute('aria-pressed'),'true')
  await button('Custom').click()
  assert.equal(await band.inputValue(),'3')
  await shot(page,'ui-equalizer-desktop')
  await button('Reset').click()
  assert.ok(await editor.locator('input').evaluateAll(inputs=>inputs.every(el=>el.value==='0')))
  assert.equal(await button('Off').getAttribute('aria-pressed'),'true')
  assert.deepEqual((await sent(page,'setting')).at(-1),{action:'setting',key:'eq',index:0})
  await button('Done').click()
  const search=page.locator('[aria-label="Search settings"]')
  assert.equal(await search.inputValue(),'graphic equalizer')
  await search.fill('1kHz')
  await page.locator('[data-setting=eq1000]').click()
  await page.locator('.choice').filter({hasText:'+6 dB'}).click()
  assert.deepEqual((await sent(page,'setting')).at(-1),{action:'setting',key:'eq1000',index:6})
  await search.fill('EQ')
  await page.locator('[data-setting=eq]').click()
  assert.equal(await band.inputValue(),'6')
  assert.equal((await sent(page,'play')).length,0)
})

test('Equalizer responds to TV remote arrows and can leave the band controls with OK',async t=>{
  const page=await openEqualizer(t,1280,720,true)
  const key=key=>patch(page,{key})
  const active=()=>page.evaluate(()=>document.activeElement.getAttribute('aria-label')||document.activeElement.textContent)
  await page.getByRole('slider',{name:'Preamp'}).focus()
  await key('ArrowRight')
  await key('Enter')
  assert.equal(await active(),'31 Hz')
  await key('ArrowRight')
  assert.equal(await active(),'62 Hz')
  for(let i=0;i<5;i++)await key('ArrowDown')
  const band=page.getByRole('slider',{name:'62 Hz'})
  assert.equal(await band.inputValue(),'-12')
  assert.deepEqual((await sent(page,'setting')).at(-1),{action:'setting',key:'eq62',index:1})
  await key('ArrowUp')
  assert.equal(await band.inputValue(),'-9')
  await shot(page,'ui-equalizer-tv')
  await key('Enter')
  assert.equal(await active(),'Done')
  await key('Enter')
  await page.locator('[data-setting=eq]').waitFor()
})

test('Equalizer uses touch-friendly portrait controls and a light theme',async t=>{
  const page=await openEqualizer(t,390,844,false,true)
  await page.locator('html[data-theme=light]').waitFor()
  const band=page.getByRole('slider',{name:'125 Hz'})
  await band.scrollIntoViewIfNeeded()
  await page.waitForTimeout(410)
  const box=await band.boundingBox()
  assert.ok(box.width>=44&&box.height>box.width)
  await page.touchscreen.tap(box.x+box.width/2,box.y+box.height*.2)
  assert.ok(Number(await band.inputValue())>0)
  assert.equal((await sent(page,'setting')).at(-1).key,'eq125')
  await shot(page,'ui-equalizer-phone')
})

test('Playback tools keep bookmarks and range playback separate from room-only Moments',async t=>{
  const page=await launch(t)
  const status=video()
  await patch(page,{video:status})
  await page.keyboard.press('Control+b')
  await page.getByRole('dialog',{name:'Playback tools'}).waitFor()
  assert.deepEqual(await sent(page,'marks'),[{action:'marks',id:1}])
  await page.getByRole('button',{name:'Add bookmark'}).click()
  assert.deepEqual((await sent(page,'marks')).at(-1),{action:'marks',id:1,keep:true,position:327000})
  await patch(page,{marks:{id:1,times:[327000]}})
  await page.getByRole('button',{name:'Mark start'}).click()
  const end=page.getByRole('button',{name:'Mark end'})
  await patch(page,{video:{...status,time:327499}})
  assert.equal(await end.isDisabled(),true)
  await patch(page,{video:{...status,time:338100}})
  await end.click()
  const range=[327000,338100]
  assert.deepEqual((await sent(page,'repeatRange')).at(-1),{action:'repeatRange',id:1,start:range[0],end:range[1]})
  await patch(page,{video:{...status,repeatRange:range}})
  await shot(page,'ui-playback-tools')
  await page.getByRole('button',{name:'Stop repeating'}).click()
  assert.deepEqual((await sent(page,'repeatRange')).at(-1),{action:'repeatRange',id:1})
  await page.getByRole('button',{name:'Remove bookmark at 5:27.000'}).click()
  assert.deepEqual((await sent(page,'marks')).at(-1),{action:'marks',id:1,keep:false,position:327000})
  await page.keyboard.press('Escape')
  await page.keyboard.press('b')
  assert.equal(await page.locator('.share-moment button').count(),1)
  await page.keyboard.press('Escape')
  await patch(page,{party:{role:'host',members:1}})
  await page.keyboard.press('Control+b')
  assert.equal(await page.locator('.playback-tools').count(),0)
  assert.equal((await sent(page,'marks')).length,3)
})

test('Next and Previous still traverse the play queue after automatic advance stops',async t=>{
  const page=await launch(t)
  const {settings}=host(false,false)
  settings[0].settings.find(s=>s.key==='autonext').index=0
  const list={id:0,title:'Play queue',ids:[2,3],looping:false}
  const ended={...video(),listId:0,id:2,state:'ended',seekable:false,time:video().duration}
  await patch(page,{video:ended,settings,playlists:[list]})
  await page.locator('.postplay').waitFor()
  assert.equal(await page.locator('.postplay [data-next]').count(),0)
  await page.keyboard.press('p')
  assert.deepEqual(await sent(page,'playList'),[{action:'playList',list:0,id:2,origin:2}])
  await page.keyboard.press('n')
  assert.deepEqual(await sent(page,'nextEpisode'),[{action:'nextEpisode',id:2}])
  await patch(page,{video:{...ended,id:3}})
  await page.locator('.ending [data-replay]').waitFor()
  await patch(page,{key:'MediaTrackPrevious'})
  assert.deepEqual((await sent(page,'playList')).at(-1),{action:'playList',list:0,id:2,origin:3})
  assert.equal((await sent(page,'restart')).length,0)
})

test('Previous restarts a single looping audio track without detaching the list',async t=>{
  const page=await launch(t)
  const library={items:items.map(v=>v.id===2?{...v,audioOnly:true}:v),rows,shelves}
  const list={id:7,title:'One song',ids:[2],looping:true}
  const track={...video(),id:2,listId:7,width:0,height:0,subtitles:[]}
  await patch(page,{library,playlists:[list],video:track})
  await page.locator('.listening').waitFor()
  await page.keyboard.press('p')
  assert.deepEqual(await sent(page,'seek'),[{action:'seek',value:0}])
  assert.deepEqual(await sent(page,'playList'),[])
  await patch(page,{video:{...track,seekable:false}})
  await page.locator('.player [aria-label="Seek"]:disabled').waitFor({state:'attached'})
  await patch(page,{key:'MediaTrackPrevious'})
  assert.deepEqual(await sent(page,'nextEpisode'),[{action:'nextEpisode',id:2}])
  await patch(page,{video:{...track,state:'ended',time:track.duration}})
  await page.locator('.postplay').waitFor()
  assert.equal(await page.locator('.postplay [data-next]').count(),0)
  await patch(page,{key:'MediaTrackNext'})
  assert.deepEqual(await sent(page,'nextEpisode'),[{action:'nextEpisode',id:2},{action:'nextEpisode',id:2}])
  assert.deepEqual(await sent(page,'restart'),[])
})

test('Native sync ignores stale stamps, a seek between cues and replies for a closed panel',async t=>{
  const page=await launch(t)
  const current=video()
  await patch(page,{video:current})
  await page.keyboard.press('s')
  await page.locator('summary').click()
  const stamp=async(name,ms,epoch)=>{
    await page.getByRole('button',{name,exact:true}).click()
    const {id,value}= (await sent(page,'cue')).at(-1)
    await patch(page,{cue:{request:value,id,stamp:[ms,epoch]}})
  }
  await stamp('See text',1000,4)
  await stamp('Hear speech',1130,5)
  await page.getByText('Timing changed. Try again.').waitFor()
  assert.equal((await sent(page,'delay')).length,0)
  await stamp('See text',3020,5)
  await page.getByRole('button',{name:'Hear speech'}).click()
  const late=(await sent(page,'cue')).at(-1)
  await page.keyboard.press('Escape')
  await patch(page,{cue:{request:late.value,id:late.id,stamp:[3425,5]}})
  assert.equal((await sent(page,'delay')).length,0)
})

test('An audio guest receives listening controls and unavailable drop readings are never zero',async t=>{
  const page=await launch(t)
  const reading={...video(),id:-2,sharedTitle:'Quiet sound',audioOnly:true,width:0,height:0}
  await patch(page,{party:{role:'guest'},video:reading})
  await page.locator('.listening').waitFor()
  assert.equal(await page.getByRole('button',{name:'Close audio'}).count(),1)
  await patch(page,{party:{role:'off'},video:{...video(),lost:null,info:[['Dropped frames','Unavailable']]}})
  await page.keyboard.press('i')
  assert.equal(await page.locator('.playback-summary .stat strong').textContent(),'Unavailable')
})

test('Playback Episodes opens a bottom rail with season art, focus, scrolling and no accidental seek',async t=>{
  for(const [w,h,tv,phone] of [[1536,795,false,false],[1280,720,true,false],[844,390,false,true]]){
    const page=await launch(t,w,h,tv,phone)
    const all=Array.from({length:38},(_,i)=>({...items[0],id:i+1,season:i<32?1:2,episode:i<32?i+1:i-31}))
    const library={items:all,rows:[{entries:all.map((_,i)=>i),current:26}],shelves:[]}
    await patch(page,{library,video:{...video(),id:27}})
    const button=page.locator('.player button[aria-label=Episodes]')
    await button.click()
    const picker=page.getByRole('dialog',{name:'Episodes'})
    await picker.waitFor()
    const list=picker.locator('.episode-list')
    assert.equal(await list.locator('.episode').count(),32)
    assert.equal(await picker.locator('.choice').count(),0)
    await picker.evaluate(el=>Promise.all(el.getAnimations().map(motion=>motion.finished)))
    const panel=await picker.boundingBox()
    approximate(panel.width,w)
    approximate(panel.y+panel.height,h)
    assert.ok(panel.y>=h*.5)
    const active=picker.locator('.episode[aria-current=true]')
    const box=await active.boundingBox()
    assert.ok(box.x>=0&&box.x+box.width<=w&&box.y+box.height<=h,JSON.stringify({box,w,h,left:await list.evaluate(el=>el.scrollLeft)}))
    assert.equal(await active.getAttribute('data-episode'),'27')
    await active.locator('img.loaded').waitFor()
    await shot(page,'episodes-bottom-'+w,50)
    if(!phone){
      await page.keyboard.press('ArrowRight')
      assert.equal(await page.locator('.episode-picker .episode:focus').getAttribute('data-episode'),'28')
      await page.keyboard.press('ArrowLeft')
      await page.keyboard.press('ArrowUp')
      assert.equal(await page.locator('.episode-picker .seasons :focus').innerText(),'Season 1')
      await page.keyboard.press('ArrowRight')
      await page.keyboard.press('Enter')
      await page.keyboard.press('ArrowDown')
      assert.equal(await page.locator('.episode-picker .episode:focus').getAttribute('data-episode'),'33')
    }else{
      await picker.getByText('Season 2',{exact:true}).tap()
    }
    assert.equal(await list.locator('.episode').count(),6)
    await page.waitForTimeout(310)
    const rect=await list.boundingBox()
    await checkOverlaySize(picker,'Episodes')
    const y=rect.y+rect.height*.32
    if(phone){
      const cdp=await page.context().newCDPSession(page)
      const touch=(type,x=0)=>cdp.send('Input.dispatchTouchEvent',{type,touchPoints:type==='touchEnd'?[]:[{x,y}]})
      await touch('touchStart',w*.8)
      for(let i=1;i<=8;i++)await touch('touchMove',w*(.8-i*.065))
      await touch('touchEnd')
    }else{
      await page.mouse.move(w*.78,y)
      await page.mouse.down()
      await page.mouse.move(w*.33,y,{steps:9})
      await page.mouse.up()
    }
    await page.waitForFunction(()=>document.querySelector('.episode-picker .episode-list')?.scrollLeft>35)
    assert.equal((await sent(page,'play')).length,0)
    assert.equal((await sent(page,'seek')).length,0)
    await page.keyboard.press('Escape')
    await picker.waitFor({state:'detached'})
    assert.equal((await sent(page,'stop')).length,0)
    await button.click()
    await picker.waitFor()
    await picker.locator('[data-episode="28"]').click()
    assert.deepEqual(await sent(page,'play'),[{action:'play',id:28}])
    await picker.waitFor({state:'detached'})
  }
})

test('Poster motion keeps the painted edges and click targets together during reversals',async t=>{
  const page=await launch(t,1536,864)
  async function cross(scope,index,next){
    await page.mouse.move(2,2)
    const cards=page.locator(scope+' .poster')
    const card=cards.nth(index),neighbor=cards.nth(next)
    await card.scrollIntoViewIfNeeded()
    await page.waitForTimeout(320)
    const before=await card.boundingBox()
    const range=()=>card.evaluate(el=>{
      const row=el.closest('.scroller,.grid')
      return [row.scrollWidth,row.scrollLeft]
    })
    const original=await range()
    await card.evaluate(el=>{
      const row=el.parentElement.parentElement
      const line=[...row.querySelectorAll('.poster')].filter(e=>e.parentElement.offsetTop===el.parentElement.offsetTop)
      const gap=parseFloat(getComputedStyle(row).columnGap)
      window.motionErrors=[]
      function check(){
        let prev
        for(const node of line){
          const face=node.querySelector('.poster-face').getBoundingClientRect()
          const art=node.querySelector('.poster-surface').getBoundingClientRect()
          if(Math.abs(face.width-art.width)>1||Math.abs(face.x-art.x)>1)window.motionErrors.push('hit area')
          if(prev&&(Math.abs(face.x-prev.right-gap)>1||Math.abs(face.top-prev.top)>1||Math.abs(face.bottom-prev.bottom)>1)){
            window.motionErrors.push({actual:face.x-prev.right,gap})
          }
          prev=face
        }
        window.sampleCardLayout=requestAnimationFrame(check)
      }
      check()
    })
    await card.hover()
    await page.waitForTimeout(340)
    const wide=await card.locator('.poster-surface').boundingBox()
    assert.ok(wide.x>=0&&wide.x+wide.width<=1536&&wide.width>before.width*1.65)
    assert.deepEqual(await range(),original)
    const outer={x:next>index?wide.x+wide.width-5:wide.x+5,y:wide.y+wide.height*.33}
    assert.equal(await page.evaluate(({x,y})=>document.elementFromPoint(x,y)?.closest('.poster')?.dataset.poster,outer),
      await card.getAttribute('data-poster'))
    for(const target of [neighbor,card,neighbor]){
      const box=await target.boundingBox()
      await page.mouse.move(box.x+box.width/2,box.y+box.height*.35)
      await page.waitForTimeout(85)
      assert.equal(await page.locator('.poster[data-expanded]').count(),1)
      assert.equal(await target.getAttribute('data-expanded'),'')
      assert.deepEqual(await target.locator('.poster-face,.poster-surface').evaluateAll(els=>
        els.map(el=>getComputedStyle(el).outlineStyle)),['none','none'])
    }
    await page.waitForTimeout(310)
    assert.deepEqual(await page.evaluate(()=>{cancelAnimationFrame(window.sampleCardLayout);return window.motionErrors.slice(0,3)}),[])
    assert.equal(await card.locator('.poster-actions button').first().evaluate(e=>getComputedStyle(e).pointerEvents),'none')
    await page.mouse.move(2,2)
    await page.waitForTimeout(320)
    approximate((await card.boundingBox()).width,before.width)
  }
  await cross('[data-rail=Local] .scroller',0,1)
  await page.locator('.top-tabs').getByText('Movies',{exact:true}).click()
  await cross('.grid',1,2)
  await cross('.grid',5,4)
  assert.equal(await page.locator('.poster[data-expanded]').count(),0)
  const faces=page.locator('.grid .poster-face')
  await faces.nth(0).focus()
  for(const i of [1,2,3,4,5,4,3,2,1]){
    const current=await faces.evaluateAll(els=>els.indexOf(document.activeElement))
    await page.keyboard.press(i>current?'ArrowRight':'ArrowLeft')
    assert.ok(await faces.nth(i).evaluate(el=>document.activeElement===el&&el.parentElement.hasAttribute('data-expanded')))
    assert.equal(await faces.nth(i).evaluate(el=>getComputedStyle(el).outlineStyle),'none')
  }
})

test('Poster surface keeps a partially visible Movies title and both click targets in the viewport',async t=>{
  const page=await launch(t,1366,560)
  await page.locator('.top-tabs').getByText('Movies',{exact:true}).click()
  const card=page.locator('.grid .poster').nth(7)
  await card.evaluate(el=>{
    const rect=el.getBoundingClientRect()
    el.closest('.feed').scrollTop+=rect.top+rect.height*.72-innerHeight
  })
  const start=await card.boundingBox()
  assert.ok(start.y+start.height>560)
  await page.mouse.move(start.x+start.width/2,start.y+start.height*.25)
  await card.locator('.poster-actions button').first().waitFor()
  await page.waitForTimeout(370)
  const area=await card.boundingBox()
  const title=await card.locator('.poster-copy').boundingBox()
  for(const button of await card.locator('.poster-actions button').all()){
    const b=await button.boundingBox()
    assert.ok(b.x>=area.x&&b.x+b.width<=area.x+area.width)
    assert.ok(title.y>=area.y&&title.y+title.height<b.y&&b.y+b.height<=560)
    assert.ok(await button.evaluate(el=>{
      const box=el.getBoundingClientRect()
      return el.contains(document.elementFromPoint(box.x+box.width/2,box.y+box.height/2))
    }))
  }
  const info=await card.getByRole('button',{name:'Info for One Summer'}).boundingBox()
  await page.mouse.click(info.x+info.width/2,info.y+info.height/2)
  await page.locator('.detail h1').getByText('One Summer',{exact:true}).or(page.locator('.detail h1').filter({hasText:'One Summer'})).first().waitFor()
  assert.equal((await sent(page,'play')).length,0)
})

test('Poster artwork arriving during hover waits until exit without replacing the local image',async t=>{
  const page=await launch(t)
  await page.locator('.top-tabs').getByText('Movies',{exact:true}).click()
  const card=page.locator('.grid [data-poster="2"]')
  const local=card.locator('.art.loaded:not(.matched-art)')
  await local.waitFor()
  const original=await local.getAttribute('src')
  await card.hover()
  await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'online',index:1})))
  await patch(page,{facts:{id:2,detail:richMovie}})
  const picture=card.locator('.matched-art.loaded')
  await picture.waitFor()
  await page.waitForTimeout(220)
  assert.equal(await picture.evaluate(el=>getComputedStyle(el).opacity),'0')
  assert.equal(await local.evaluate(el=>getComputedStyle(el).opacity),'1')
  assert.equal(await local.getAttribute('src'),original)
  const downloaded=await picture.getAttribute('src')
  await page.mouse.move(1,1)
  await page.waitForFunction(el=>getComputedStyle(el).opacity==='1',await picture.elementHandle())
  await card.hover()
  assert.equal(await picture.getAttribute('src'),downloaded)
  assert.equal(await page.locator('.grid-info,.rail-preview').count(),0)
  assert.ok(!(await page.locator('.collection').innerText()).includes(richMovie.description))
})

test('An empty card can reveal its first image while the pointer stays on it',async t=>{
  const page=await launch(t)
  let release
  const held=new Promise(resolve=>{release=resolve})
  await page.route('**/art/77/card',async route=>{
    await held
    await route.fallback()
  })
  const film={...items[1],id:77,title:'Snowfall'}
  await patch(page,{library:{items:[film],rows:[{entries:[0],current:0}],shelves:[]}})
  const card=page.locator('.scroller [data-poster="77"]').first()
  try{
    await card.hover()
    assert.equal(await card.locator('.art.loaded').count(),0)
  }finally{release()}
  const poster=card.locator('.art.loaded').first()
  await poster.waitFor()
  await page.waitForFunction(image=>getComputedStyle(image).opacity==='1',await poster.elementHandle())
  assert.ok(await card.evaluate(el=>el.matches(':hover')))
})

test('Poster fallback keeps the logo clear of the single title across Home and Movies',async t=>{
  const page=await launch(t)
  await page.route('**/art/77/card',route=>route.fulfill({status:404,body:''}))
  const film={...items[1],id:77,title:'Rain Over the City'}
  await patch(page,{library:{items:[items[2],film],rows:[{entries:[0],current:0},{entries:[1],current:1}],shelves:[]}})
  async function cover(scope){
    const card=page.locator(scope+' [data-poster="77"]')
    await card.locator('.art[hidden]').waitFor({state:'attached'})
    assert.equal(await card.locator('.poster-face').textContent(),film.title)
    assert.equal(await card.locator('strong').count(),1)
    const fill=await card.locator('.poster-surface').evaluate(el=>{
      const style=getComputedStyle(el)
      return [style.backgroundImage,style.backgroundColor]
    })
    assert.deepEqual(fill,['none','rgb(0, 0, 0)'])
    const title=await card.locator('strong').boundingBox(),tile=await card.boundingBox()
    const mark=await card.locator('.poster-fallback .open-mark').boundingBox()
    assert.ok(mark.height>0&&title.height>0&&title.y>mark.y+mark.height&&title.y+title.height<tile.y+tile.height*.97)
    return fill
  }
  const ink=await cover('[data-rail=Local]')
  await page.locator('.top-tabs').getByText('Movies',{exact:true}).click()
  assert.deepEqual(await cover('.grid'),ink)
  assert.equal(await page.locator('.matched-art').count(),0)
  await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'online',index:1})))
  await patch(page,{facts:{id:77,detail:richMovie}})
  await page.locator('.grid [data-poster="77"] .matched-art.loaded').waitFor()
  assert.equal(await page.locator('.grid [data-poster="77"] strong').count(),1)
})

test('A completed manual refresh retries missing local covers while preserving decoded posters',async t=>{
  const page=await launch(t)
  let tries=0
  await page.route('**/art/78/card',route=>++tries===1?route.fulfill({status:404,body:''}):route.fallback())
  const film={...items[1],id:78,title:'New Print'}
  await page.locator('.top-tabs').getByText('Movies',{exact:true}).click()
  await patch(page,{library:{items:[items[2],film],rows:[{entries:[0],current:0},{entries:[1],current:1}],shelves:[]}})
  const card=page.locator('.grid [data-poster="78"]')
  const existing=page.locator('.grid [data-poster="3"] .art.loaded')
  await card.locator('.art[hidden]').waitFor({state:'attached'})
  await card.locator('.poster-fallback').waitFor()
  const stable=await existing.getAttribute('src')
  await patch(page,{refreshingLibrary:true})
  await patch(page,{refreshingLibrary:false})
  await card.locator('.art.loaded').waitFor()
  await card.locator('.poster-fallback').waitFor({state:'hidden'})
  assert.equal(await existing.getAttribute('src'),stable)
  assert.equal(tries,2)
})

test('Phone navigation has one heading and add action, aligned controls, tracks and safe insets',async t=>{
  for(const w of [320,360,390,412,480,768]){
    const page=await launch(t,w,Math.round(w*2.13),false,true)
    const size=w<=360?'105%':'100%'
    await page.addStyleTag({content:':root{--safe-t:31px;--safe-b:16px}body{-webkit-text-size-adjust:'+size+'}'})
    const check=async()=>{
      const errors=await page.evaluate(()=>{
        const issues=[],nav=document.querySelector('.navbar')
        const nodes=[...nav.querySelectorAll('button,h1')]
        const visible=nodes.filter(v=>v.clientWidth)
        for(const [i,v] of visible.entries()){
          const b=v.getBoundingClientRect(),name=v.ariaLabel||v.innerText
          if(b.left<-1||b.right>innerWidth+1||b.top<30||v.scrollWidth>v.clientWidth+1)issues.push(name+' is clipped')
          for(const y of visible.slice(i+1)){
            const t=y.getBoundingClientRect()
            if(Math.min(t.right,b.right)>Math.max(t.left,b.left)+1)issues.push(name+' overlaps '+y.ariaLabel)
          }
        }
        return issues
      })
      assert.deepEqual(errors,[],w+'px header: '+JSON.stringify(errors))
      assert.equal(await page.locator('.app [aria-label^="Add "]:visible').and(page.locator('.navbar button,.collection-title button')).count(),1)
    }
    await check()
    assert.equal(await page.locator('.navbar [aria-label="Continue Watching"]').count(),0)
    await page.locator('.bottom-bar [aria-label="Search"]').tap()
    await page.locator('input[aria-label="Search"]').waitFor()
    await check()
    assert.equal(await page.getByRole('heading',{name:'Continue Watching'}).count(),0)
    assert.equal(await page.locator('[data-rail="Continue Watching"]').count(),0)
    assert.equal(await page.locator('.bottom-bar [aria-current=page]').count(),1)
    if(w===360||w===412)await shot(page,'ui-mobile-search-'+w)
    await page.locator('input[aria-label="Search"]').fill('detour')
    assert.equal(await page.locator('.grid .poster').count(),1)
    await page.locator('.grid .poster-face').first().tap()
    await patch(page,{streams:{...streams(),id:4}})
    await page.waitForTimeout(415)
    const close=page.locator('.detail [aria-label="Close details"]')
    const more=page.locator('.detail [aria-label="More options"]')
    const a=await close.boundingBox(),b=await more.boundingBox()
    approximate(a.y,b.y)
    approximate(a.x,w-b.x-b.width)
    assert.ok(a.y>=31&&a.y<46)
    assert.equal(await page.locator('.detail .handle').count(),0)
    const cards=await page.locator('.language-card').evaluateAll(v=>v.map(x=>x.getBoundingClientRect()))
    const actions=await page.locator('.detail-actions .cta').evaluateAll(v=>v.map(x=>x.getBoundingClientRect()))
    assert.equal(cards.length,2)
    assert.equal(actions.length,1)
    approximate(actions[0].left,cards[0].left)
    const reaction=await page.locator('.title-reactions').boundingBox()
    assert.ok(actions[0].right<reaction.x&&reaction.x+reaction.width<=cards[1].right+1)
    if(w===412)await shot(page,'ui-mobile-aligned-details')
    await close.tap()
    await page.locator('.mobile-section [aria-label="Back to Home"]').tap()
    await page.locator('.home-filters').waitFor()
    assert.equal(await page.locator('.navbar [aria-label=Search],.navbar [aria-label=Settings]').count(),0)
    await page.locator('.bottom-bar [aria-label=Search]').tap()
    await check()
    await page.locator('input[aria-label=Search]').fill('detour')
    assert.equal(await page.locator('.grid .poster').count(),1)
    await page.close()
  }
})

async function assertClearDelta(page,text){
  const notice=page.locator('.seek-notice,.speed-badge.seek-delta')
  assert.deepEqual(await notice.evaluate(el=>{
    const style=getComputedStyle(el)
    return [el.textContent,style.color,style.backgroundColor,style.boxShadow,style.backdropFilter]
  }),[text,'rgb(255, 255, 255)','rgba(0, 0, 0, 0)','none','none'])
}

test('Rapid skip presses at the button edge never fall through to pause or lose the controls',async t=>{
  for(const [mode,compat] of [['windows',false],['phone',false],['tv',false],['phone',true],['tv',true]]){
    const tv=mode==='tv',phone=mode==='phone'
    const data=host(tv,phone)
    data.settings[0].settings.push({key:'hide',label:'Hide controls after',values:['3 seconds'],index:0})
    const page=await launch(t,phone?844:1280,phone?390:720,tv,phone,data,compat)
    await page.clock.install()
    const sample=video()
    await patch(page,{video:sample})
    await page.locator('.transport-center .skip').first().waitFor()
    await page.waitForTimeout(380)
    const assertClear=async button=>{
      const appearance=await button.evaluate(el=>{
        const style=getComputedStyle(el)
        return [style.backgroundColor,style.backgroundImage,style.backdropFilter,style.filter,
          style.boxShadow,style.outlineWidth,getComputedStyle(el.querySelector('svg')).color]
      })
      assert.deepEqual(appearance,['rgba(0, 0, 0, 0)','none','none','none','none','0px','rgb(255, 255, 255)'],
        JSON.stringify({mode,compat}))
    }
    const expected=[]
    for(const state of ['playing','paused']){
      await patch(page,{video:{...sample,state}})
      await page.waitForTimeout(50)
      for(const [side,count] of [[1,3],[0,2],[1,2],[0,3]]){
        const button=page.locator('.transport-center .skip').nth(side)
        const b=await button.boundingBox()
        const x=side?b.x+b.width-1.5:b.x+1.5,y=b.y+b.height/2
        if(tv)await button.focus()
        else if(!phone)await page.mouse.move(x,y)
        // Start a burst just before the previous hide deadline.
        await page.clock.fastForward(2350)
        await assertClear(button)
        assert.deepEqual(await button.boundingBox(),b)
        for(let i=0;i<count;i++){
          if(tv)await page.keyboard.press('Enter')
          else if(phone)await page.touchscreen.tap(x,y)
          else{
            await page.mouse.down({clickCount:i+1})
            await page.waitForTimeout(95)
            if(!i)await assertClear(button)
            assert.ok(await button.evaluate((el,{x,y})=>document.elementFromPoint(x,y)===el,{x,y}),
              JSON.stringify({mode,side,state,i}))
            await page.mouse.up({clickCount:i+1})
          }
          if(!i)await assertClearDelta(page,side?'+10 s':'−10 s')
          expected.push(side?10000:-10000)
          await page.clock.fastForward(335)
          assert.equal(await page.locator('.player.shown').count(),1,JSON.stringify({mode,side,state,i}))
        }
        assert.deepEqual((await sent(page,'seekBy')).map(a=>a.value),expected,mode)
        assert.deepEqual(await sent(page,'pause'),[],mode)
        assert.deepEqual(await sent(page,'mediaPlaying'),[],mode)
      }
    }
    await page.clock.fastForward(3200)
    await page.locator('.player.hidden').waitFor({state:'attached'})
    await page.close()
  }
})

test('Relative keys always go to the live clock, even after controls stop reporting time',async t=>{
  for(const phone of [false,true]){
    const page=await launch(t,phone?844:1280,phone?390:720,false,phone)
    const stale=video()
    await patch(page,{video:stale})
    await page.locator('.player').waitFor()
    // No new position or acknowledgement has reached React. The decoder
    // can already be minutes ahead. Never derive target from that old tick.
    await page.waitForFunction(()=>window.commands.some(v=>v.action==='controls'&&!v.value))
    for(const key of ['ArrowRight','ArrowRight','ArrowLeft','ArrowRight'])await page.keyboard.press(key)
    assert.equal(await page.locator('.player.hidden').count(),1)
    assert.equal((await sent(page,'controls')).at(-1).value,false)
    assert.equal(await page.locator('.speed-badge').count(),0)
    await page.mouse.move(120,141)
    await page.locator('.player.shown').waitFor()
    await page.getByRole('slider',{name:'Seek'}).press('ArrowRight')
    await page.getByRole('button',{name:'Back 10 seconds'}).click()
    await page.getByRole('button',{name:'Forward 10 seconds'}).click()
    assert.equal((await sent(page,'seek')).length,0)
    const jumps=await sent(page,'seekBy')
    assert.ok(jumps.every(x=>x.id===stale.id))
    assert.deepEqual(jumps.map(x=>x.value),[10000,10000,-10000,10000,10000,-10000,10000])
    await patch(page,{video:{...stale,id:2,state:'paused'}})
    await page.keyboard.press('ArrowRight')
    assert.deepEqual((await sent(page,'seekBy')).at(-1),{action:'seekBy',id:2,value:10000})
  }
})

test('Removed favorites never reappear from older library snapshots or either phone layout',async t=>{
  for(const [phone,full] of [[false,false],[true,false],[true,true]]){
    const page=await launch(t,phone?390:1280,phone?844:720,false,phone)
    const old=host(false,phone)
    if(full)old.settings[0].settings[0].index=1
    old.library={...old.library,items:items.map(v=>({...v,saved:true})),shelves:[...shelves,{title:'My List',rows:[0,1]}]}
    await patch(page,old)
    const clean=async()=>{
      assert.equal(await page.locator('[aria-label*="My List"],[data-rail="My List"]').count(),0)
      assert.doesNotMatch(await page.locator('.app').textContent(),/My List/)
    }
    await clean()
    await page.getByRole('button',{name:'Details for Last Tide'}).click()
    await page.locator('.detail').waitFor()
    await clean()
    await openTitleOptions(page)
    await clean()
    assert.equal((await sent(page,'save')).length,0)
  }
})

const serverItems=[
  {id:1,title:'Coast · S1 E1',audioOnly:false,folder:'Screenings',bytes:2726000000},
  {id:2,title:'Morning Walk',audioOnly:true,folder:'Music',bytes:13000000}
]
const serverFolders=[{id:4,name:'Screenings',count:1},{id:6,name:'Music',count:1}]
async function localPanel(page){
  await patch(page,{party:{role:'off'},server:{role:'off'}})
  await page.locator('.browse-page [aria-label=Share]').click()
  await page.getByRole('button',{name:'Local Share',exact:true}).click()
  await page.getByRole('dialog',{name:'Local Server'}).waitFor()
  assert.equal((await sent(page,'serverScan')).length,0)
}
test('Local Server requires reviewed folders before sharing, rotates codes, and stops explicitly',async t=>{
  const page=await launch(t,1280,720)
  await localPanel(page)
  const role=(name)=>page.getByRole('button',{name})
  await shot(page,'ui-server-start',350)
  await role('Share a folder').click()
  assert.equal((await sent(page,'serverPick')).length,1)
  assert.equal((await sent(page,'serverStart')).length,0)
  const review={role:'off',items:serverItems,folders:serverFolders}
  await patch(page,{server:review})
  await role('Remove Music').click()
  assert.deepEqual(await sent(page,'serverRemove'),[{action:'serverRemove',id:6}])
  await page.keyboard.press('Escape')
  assert.equal((await sent(page,'serverClear')).length,1)
  assert.equal((await sent(page,'serverStart')).length,0)
  await patch(page,{server:{role:'off'}})
  await page.locator('.browse-page [aria-label=Share]').click()
  await role('Local Share').click()
  await role('Share a folder').click()
  await patch(page,{server:review})
  await shot(page,'ui-server-review',320)
  await role('Start sharing').click()
  assert.deepEqual(await sent(page,'serverStart'),[{action:'serverStart'}])
  const host={...review,role:'host',code:'00001234',room:'ABCDEF',members:0}
  await patch(page,{server:host})
  assert.equal(await page.locator('.host-pin output').textContent(),'0000 1234')
  await patch(page,{server:{...host,code:null,members:1}})
  assert.equal(await page.locator('.host-pin').count(),0)
  await role('New pairing code').click()
  assert.equal((await sent(page,'serverRenew')).length,1)
  await page.keyboard.press('Escape')
  assert.equal((await sent(page,'serverLeave')).length,0)
  assert.ok(await page.locator('.navbar [aria-label=Cast]').isDisabled())
  await page.locator('.browse-page [aria-label=Share]').click()
  assert.ok(await role('Watch Party').isDisabled())
  await role('Local Share').click()
  await role('Stop sharing').click()
  assert.equal((await sent(page,'serverLeave')).length,1)
  await patch(page,{server:{role:'off'}})
  await role('Share a movie').waitFor()
})

test('Local Server hosts confirm changes without interrupting other guests',async t=>{
  const page=await launch(t,960,720)
  await localPanel(page)
  const role=name=>page.getByRole('button',{name,exact:true})
  const host={role:'host',room:'ABCDEF',code:'00001234',members:2,devices:[1,4],
    items:serverItems,folders:serverFolders}
  await patch(page,{server:host})
  await role('Cancel code').click()
  assert.equal((await sent(page,'serverCancelCode')).length,1)
  await role('Disconnect Device 4').click()
  assert.equal((await sent(page,'serverKick')).length,0)
  await role('Cancel').click()
  await role('Disconnect Device 1').click()
  await role('Disconnect now').click()
  assert.deepEqual(await sent(page,'serverKick'),[{action:'serverKick',id:1}])
  await role('Add folder').click()
  const pending={folder:{id:7,name:'Interviews',count:1},
    items:[{...serverItems[0],id:3,title:'Interview',folder:'Interviews'}]}
  await patch(page,{server:{...host,pending}})
  assert.equal((await sent(page,'serverAdd')).length,0)
  await role('Share folder').click()
  assert.deepEqual(await sent(page,'serverAdd'),[{action:'serverAdd',id:7}])
  await patch(page,{server:host})
  await role('Remove Music').click()
  assert.equal((await sent(page,'serverRemove')).length,0)
  await role('Remove folder').click()
  assert.deepEqual(await sent(page,'serverRemove'),[{action:'serverRemove',id:6}])
  assert.equal((await sent(page,'serverLeave')).length,0)
  await patch(page,{server:{...host,folders:serverFolders.slice(0,1),items:serverItems.slice(0,1)}})
  await role('Remove Screenings').click()
  await role('Stop and remove').click()
  assert.equal((await sent(page,'serverLeave')).length,1)
})

test('Local Server browsers use an eight-digit code, filter folders and keep the player independent',async t=>{
  for(const [w,h,tv,phone] of [[1280,720,false,false],[390,844,false,true],[1280,720,true,false]]){
    const page=await launch(t,w,h,tv,phone,sharingHost(tv,phone))
    await page.locator('.browse-page [aria-label=Share]').click()
    const button=name=>page.getByRole('button',{name,exact:true})
    await page.getByRole('button',{name:/Find a server/}).click()
    assert.equal((await sent(page,'serverScan')).length,1)
    await patch(page,{server:{role:'off',rooms:['ABC123','DEF456']}})
    await shot(page,'find-server-two-servers-'+(tv?'tv':phone?'phone':'desktop'),220)
    await page.getByRole('button',{name:/ABC123.*Local Share/}).click()
    const field=page.getByRole('textbox',{name:'Server code'})
    await field.fill('012 345')
    assert.ok(await button('Connect').isDisabled())
    await page.getByRole('button',{name:/DEF456.*Local Share/}).click()
    assert.equal(await field.inputValue(),'')
    await field.fill('0123 4567')
    await button('Connect').click()
    assert.deepEqual(await sent(page,'serverJoin'),[{action:'serverJoin',room:'DEF456',code:'01234567'}])
    assert.equal(await field.inputValue(),'')
    await patch(page,{server:{role:'off',rooms:['ABC123','DEF456'],message:'Could not join. Check the server and request a new code.'}})
    await page.getByRole('alert').filter({hasText:'Could not join.'}).waitFor()
    assert.equal(await page.locator('[data-server-id]').count(),0)
    await page.getByRole('button',{name:/ABC123.*Local Share/}).click()
    await field.fill('0000 1234')
    await button('Connect').click()
    assert.deepEqual(await sent(page,'serverJoin'),[
      {action:'serverJoin',room:'DEF456',code:'01234567'},
      {action:'serverJoin',room:'ABC123',code:'00001234'}
    ])
    await patch(page,{server:{role:'guest',room:'ABC123',items:serverItems}})
    assert.equal(await page.locator('[data-server-id]').count(),2)
    assert.equal((await sent(page,'play')).length,0)
    await shot(page,'ui-server-guest-'+(tv?'tv':phone?'phone':'desktop'),400)
    await button('Music').click()
    assert.equal(await page.locator('[data-server-id]').count(),1)
    await button('All').click()
    await page.getByRole('searchbox',{name:'Search shared files'}).fill('morning')
    await page.locator('[data-server-id="2"]').click()
    assert.deepEqual(await sent(page,'serverPlay'),[{action:'serverPlay',id:2}])
    const sample={...video(),sharedTitle:'Morning Walk',audioOnly:true,localServer:true,id:2147483647,mediaId:2,width:0,height:0}
    if(phone)await page.setViewportSize({width:h,height:w})
    await patch(page,{video:sample})
    await page.locator('.listening').waitFor()
    assert.equal(await button('Moments').count(),0)
    assert.equal(await button('Watch Party').count(),0)
    await button('Picture-in-picture').click()
    assert.deepEqual(await sent(page,'pip'),[{action:'pip',id:sample.id,mediaId:2}])
    await button('Pause').click()
    await button('Forward 10 seconds').click()
    assert.equal((await sent(page,'pause')).length,1)
    assert.deepEqual(await sent(page,'seekBy'),[{action:'seekBy',id:2147483647,value:10000,mediaId:2}])
    await button('Playback info').click()
    await page.getByRole('button',{name:'Controls',exact:true}).click()
    for(const name of ['Playlists','Playback tools','Sleep timer','Share audio'])assert.equal(await button(name).count(),0)
    await page.keyboard.press('Escape')
    await button('Close audio').click()
    await patch(page,{video:null})
    if(phone)await page.setViewportSize({width:w,height:h})
    assert.equal(await page.getByRole('searchbox',{name:'Search shared files'}).inputValue(),'morning')
    await button('Disconnect').click()
    assert.equal((await sent(page,'serverLeave')).length,1)
    await patch(page,{server:{role:'off'}})
    assert.equal(await page.locator('[data-server-id]').count(),0)
  }
})

test('Visible artwork lookup batches only local video IDs with consent, separate from title details',async t=>{
  const page=await launch(t)
  await page.waitForTimeout(420)
  assert.deepEqual(await sent(page,'posterBatch'),[])
  const prefs=host(false,false).settings
  prefs[0].settings.find(s=>s.key==='online').index=1
  await patch(page,{settings:prefs})
  await page.waitForFunction(()=>window.commands.some(c=>c.action==='posterBatch'))
  const {action,ids,...rest}=(await sent(page,'posterBatch'))[0]
  assert.equal(action,'posterBatch')
  assert.deepEqual(rest,{})
  assert.ok(ids.includes(2)&&ids.length<=16&&new Set(ids).size===ids.length)
  const detail={id:'tt1234567',cast:'Ana Test',description:'Still in focus',rating:'8.0',episodes:[]}
  await patch(page,{facts:{id:1,detail}})
  await patch(page,{posterMatch:{id:2,imdb:'tt1234568'}})
  await page.locator('[data-rail=Local] [data-poster="2"] .matched-art.loaded').waitFor()
  assert.match(await page.locator('.hero').innerText(),/Still in focus/)
  prefs[0].settings.find(s=>s.key==='online').index=0
  await patch(page,{settings:prefs})
  await patch(page,{posterMatch:{id:2,imdb:'tt1234568'}})
  assert.equal(await page.locator('.matched-art').count(),0)
})

test('Back after a real video requeues only interrupted visible posters and never sends local titles',async t=>{
  const page=await launch(t)
  const settings=host(false,false).settings
  for(const s of settings[0].settings){if(s.key==='online')s.index=1;if(s.key==='previews')s.index=0}
  await patch(page,{settings})
  await page.waitForFunction(()=>window.commands.some(c=>c.action==='posterBatch'&&c.ids.includes(2)&&c.ids.includes(3)))
  await patch(page,{posterMatch:{id:2,imdb:'tt1234568'}})
  const art=page.locator('[data-rail=Local] [data-poster="2"] .matched-art.loaded')
  await art.waitFor()
  const original=await art.getAttribute('src')
  await patch(page,{video:video()})
  await page.locator('.player').waitFor()
  await page.evaluate(()=>window.commands.length=0)
  await page.waitForTimeout(500)
  assert.equal((await sent(page,'posterBatch')).length,0)
  await patch(page,{video:null})
  await page.waitForFunction(()=>window.commands.some(c=>c.action==='posterBatch'&&c.ids.includes(3)))
  for(const message of await sent(page,'posterBatch')){
    assert.deepEqual(Object.keys(message).sort(),['action','ids'])
    assert.ok(!message.ids.includes(2)&&message.ids.every(Number.isSafeInteger))
  }
  assert.equal(await art.getAttribute('src'),original)
  await patch(page,{posterMatch:{id:3,imdb:'tt1234569'}})
  await page.locator('[data-rail=Local] [data-poster="3"] .matched-art.loaded').waitFor()
})

test('A declined visible poster retries without hover and a partial metadata result preserves cast and story',async t=>{
  const page=await launch(t)
  let attempts=0
  await page.route('**/matched/2/poster',route=>{
    if(++attempts===1)return route.fulfill({status:503,body:''})
    return route.fallback()
  })
  const settings=host(false,false).settings
  for(const s of settings[0].settings){if(s.key==='online')s.index=1;if(s.key==='previews')s.index=0}
  await patch(page,{settings})
  await patch(page,{posterMatch:{id:2,imdb:'tt1234568'}})
  await page.locator('[data-rail=Local] [data-poster="2"] .matched-art.loaded').waitFor()
  assert.equal(attempts,2)
  const detail={...richMovie,id:'tt1234567',description:'Already verified story',cast:'Asha, Seema'}
  await patch(page,{facts:{id:1,detail}})
  await patch(page,{facts:{id:1,detail:{id:detail.id,year:detail.year,description:'',cast:'',episodes:[]},pending:true}})
  assert.match(await page.locator('.hero').innerText(),/Already verified story/)
  await page.getByRole('button',{name:'Details for Last Tide'}).click()
  assert.match(await page.locator('.synopsis').innerText(),/Already verified story/)
  assert.match(await page.locator('.cast-list').innerText(),/Asha/)
  await patch(page,{facts:{id:1,detail:{id:'tt1234569',year:'2023',cast:'',description:'',episodes:[]}}})
  assert.equal(await page.locator('.synopsis,.cast-list').count(),0)
  settings[0].settings.find(s=>s.key==='online').index=0
  await patch(page,{settings})
  await patch(page,{facts:{id:1,detail}})
  assert.equal(await page.locator('.matched-art,.synopsis,.cast-list').count(),0)
})

test('Visible unresolved IDs retry once, then stay idle until a new session or reconnect',async t=>{
  const page=await launch(t)
  await page.clock.install()
  const settings=host(false,false).settings
  for(const s of settings[0].settings){if(s.key==='online')s.index=1;if(s.key==='previews')s.index=0}
  await patch(page,{settings})
  await page.waitForFunction(()=>window.commands.some(c=>c.action==='posterBatch'&&c.ids.includes(2)&&c.ids.includes(3)))
  await patch(page,{posterMatch:{id:2,imdb:'tt1234568'}})
  await page.locator('[data-rail=Local] [data-poster="2"] .matched-art.loaded').waitFor()
  const count=async id=>(await sent(page,'posterBatch')).filter(c=>c.ids.includes(id)).length
  await page.clock.fastForward(16000)
  await page.clock.fastForward(15000)
  assert.equal(await count(2),1)
  assert.equal(await count(3),2)
  await page.clock.fastForward(60000)
  assert.equal(await count(3),2)
  await page.context().setOffline(true)
  await page.locator('.matched-art').waitFor({state:'detached'})
  await page.context().setOffline(false)
  await page.waitForFunction(()=>window.commands.filter(c=>c.action==='posterBatch'&&c.ids.includes(2)).length===2)
  assert.equal(await count(3),3)
})

test('Refresh library drops a deleted title from all shelves and retains another episode and its resume point',async t=>{
  for(const [w,h,tv,phone] of [[1366,768,false,false],[360,800,false,true],[1280,720,true,false]]){
    const page=await launch(t,w,h,tv,phone)
    const env=host(tv,phone)
    env.device.refreshLibrary=true
    await patch(page,env)
    const history='[data-rail="Continue Watching"]'
    const removed='[data-poster="4"]'
    await page.locator(history+' '+removed).waitFor()
    const open=async()=>{
      const button=page.locator('.navbar [aria-label="Add video"],.navbar [aria-label="Add local video"]')
      if(await button.isVisible())await button.click()
      else await page.locator('.navbar [aria-label="Browse"]').click()
    }
    await open()
    await page.getByRole('button',{name:'Refresh library',exact:true}).click()
    assert.deepEqual(await sent(page,'refreshLibrary'),[{action:'refreshLibrary'}])
    await patch(page,{refreshingLibrary:true})
    await open()
    assert.equal(await page.getByRole('button',{name:'Refreshing library…'}).isDisabled(),true)
    await page.keyboard.press('Escape')
    const clean={items:items.filter(v=>v.id!==4),
      rows:rows.filter(r=>r.current!==3).map(row=>({current:row.current>3?row.current-1:row.current,
        entries:row.entries.map(i=>i>3?i-1:i)})),
      shelves:[{title:'Continue Watching',rows:[0]},{title:'Recently Added',rows:Array.from({length:rows.length-1},(_,i)=>i)}]}
    await patch(page,{library:clean,playlists:[],refreshingLibrary:false,notice:'Removed 1 missing title.'})
    assert.equal(await page.locator(removed).count(),0)
    assert.equal(/5:27/.test(await page.locator(history+' [data-poster="1"]').innerText()),!tv&&!phone)
    assert.equal((await sent(page,'forget')).length,0)
    assert.equal((await sent(page,'play')).length,0)
    if(!tv&&!phone){
      await page.keyboard.press('F5')
      assert.equal((await sent(page,'refreshLibrary')).length,2)
    }
    await page.close()
  }
})

async function checkCardTimelines(cards) {
  const gaps=await cards.evaluateAll(lines=>lines.map(line=>{
    const card=line.parentElement.getBoundingClientRect(),bar=line.getBoundingClientRect()
    const icon=line.parentElement.querySelector(':scope > i, :scope > svg')
    return [bar.left-card.left,card.right-bar.right,card.width,(card.bottom-bar.bottom)/card.height,
      icon?bar.top-icon.getBoundingClientRect().bottom:1]
  }))
  assert.ok(gaps.length)
  for(const [left,right,width,bottom,clear] of gaps){
    assert.ok(Math.abs(left-right)<1&&Math.abs(left/width-.085)<.005&&Math.abs(bottom-.07)<.005&&clear>0,JSON.stringify(gaps))
  }
}

test('Watch progress stays on history, movie and episode cards, with the desktop Home history row',async t=>{
  for(const [tv,phone] of [[false,false],[false,true],[true,false]]){
    const page=await launch(t,phone?390:1440,phone?844:900,tv,phone)
    assert.equal(await page.locator('[aria-label="Library"]').count(),0)
    const shelf=page.locator('[data-rail="Continue Watching"]')
    assert.equal(await shelf.locator('.progress').count(),phone||tv?0:2)
    if(phone||tv)assert.doesNotMatch(await shelf.innerText(),/5:27|0:42/)
    assert.equal(await page.locator('.hero .progress,[data-rail="Local"] .progress').count(),0)
    assert.doesNotMatch(await page.locator('[data-rail="Local"]').innerText(),/5:27|0:42/)
    await page.getByRole('button',{name:'Details for Last Tide'}).click()
    assert.equal(await page.locator('.detail .episode .progress').count(),1)
    await shot(page,'episode-timeline-'+(tv?'tv':phone?'mobile':'desktop'))
    await checkCardTimelines(page.locator('.detail .episode .progress'))
    assert.doesNotMatch(await page.locator('.detail').innerText(),/5:27|19 min left/)
    assert.equal(await page.locator('[data-detail-play]').innerText(),'Resume')
    await page.locator('.detail [aria-label="Close details"]').click()
    assert.equal(await page.locator('.navbar [aria-label="Continue Watching"]').count(),0)
    assert.equal(await page.locator('[data-rail="Continue Watching"] .progress').count(),phone||tv?0:2)
    assert.equal(await page.locator('.grid').count(),0)
    await page.close()
  }
})

test('Fix title match accepts only an IMDb ID, updates one series and can return to automatic matching',async t=>{
  for(const [width,height,tv,phone] of [[1280,720,false,false],[390,844,false,true],[1280,720,true,false]]){
    const page=await launch(t,width,height,tv,phone)
    const env=host(tv,phone)
    env.device.metadataMatch=true
    for(const s of env.settings[0].settings)if(s.key==='previews')s.index=0
    await patch(page,env)
    await page.getByRole('button',{name:'Details for Last Tide'}).click()
    const options=page.getByRole('button',{name:'More options'})
    const change=page.getByRole('button',{name:'Fix title match'})
    await options.click()
    await change.click()
    assert.equal(await page.locator('#match-id').count(),0)
    await page.getByRole('button',{name:'Turn on online title details'}).click()
    await page.locator('#match-id').waitFor()
    await page.keyboard.press('Escape')
    env.settings[0].settings.find(s=>s.key==='online').index=1
    await patch(page,{settings:env.settings,facts:{id:1,detail:{...richMovie,id:'tt7654321',description:'Old synopsis'}}})
    await options.click()
    await change.click()
    const dialog=page.getByRole('dialog',{name:'Fix title match'})
    const input=dialog.getByRole('textbox',{name:'IMDb title ID'})
    const button=dialog.getByRole('button',{name:'Use this ID'})
    for(const bad of ['123','not an id','https://example.invalid/tt0123456','tt1234567890123','tt1234567/extra',
      'https://imdb.com.example.org/title/tt0123456/','https://www.imdb.com/name/nm1234567/','tt0000000']){
      await input.fill(bad)
      assert.equal(await button.isDisabled(),true)
      await input.press('Enter')
    }
    assert.equal((await sent(page,'setMetadataId')).length,0)
    for(const valid of ['0123456',' TT0123456 ','https://m.imdb.com/title/tt0123456/',
        'https://www.imdb.com/title/tt0123456/?ref_=share&private=test-private-parameter']){
      await input.fill(valid)
      assert.ok(await button.isEnabled())
    }
    if(!tv)await shot(page,'ui-fix-match-'+width,220)
    await button.click()
    assert.deepEqual(await sent(page,'setMetadataId'),[{action:'setMetadataId',id:1,value:'tt0123456'}])
    const updated={...env.library,items:items.map(v=>v.episode?{...v,metadataId:'tt0123456'}:v)}
    await patch(page,{library:updated})
    await patch(page,{posterMatch:{id:1,imdb:'tt0123456'}})
    await page.locator('.detail .matched-art.loaded').first().waitFor()
    assert.equal(await page.evaluate(()=>JSON.stringify(window.commands).includes('test-private-parameter')),false)
    await patch(page,{facts:{id:1,detail:{...richMovie,id:'tt7654321',description:'Stale reply'}}})
    assert.equal(await page.locator('.synopsis').count(),0)
    await patch(page,{facts:{id:1,detail:{...richMovie,id:'tt0123456',description:'Corrected synopsis'}}})
    assert.equal(await page.locator('.synopsis').innerText(),'Corrected synopsis')
    await options.click()
    await change.click()
    assert.equal(await input.inputValue(),'tt0123456')
    await dialog.getByRole('button',{name:'Retry this ID'}).click()
    assert.equal((await sent(page,'setMetadataId')).length,2)
    await options.click()
    await change.click()
    await dialog.getByRole('button',{name:'Use automatic matching'}).click()
    assert.deepEqual((await sent(page,'setMetadataId')).at(-1),{action:'setMetadataId',id:1,value:null})
    await patch(page,{library:env.library})
    assert.equal(await page.locator('.synopsis').count(),0)
    assert.equal((await sent(page,'play')).length,0)
    assert.equal((await sent(page,'preview')).length,0)
    await page.close()
  }
})

test('Series have one separate audio card and subtitle card with matching baselines above Episodes',async t=>{
  const page=await launch(t,1440,810)
  await page.getByRole('button',{name:'Details for Last Tide'}).click()
  const tracks=streams()
  tracks.audio=tracks.audio.filter(t=>t.selected||t.id===4)
  tracks.audio[0].atmos=true
  await patch(page,{streams:tracks})
  const cards=page.locator('.detail [data-track-card]')
  assert.equal(await cards.count(),2)
  assert.equal(await page.locator('.detail .detail-actions [aria-haspopup=dialog]').count(),0)
  await cards.first().scrollIntoViewIfNeeded()
  await page.waitForTimeout(420)
  const [left,right]=await cards.evaluateAll(list=>list.map(el=>({
    top:el.getBoundingClientRect().top,bottom:el.getBoundingClientRect().bottom,
    chosen:el.querySelector('.chosen').getBoundingClientRect().bottom,
    title:el.querySelector('strong').getBoundingClientRect().top,
    episodesTop:document.querySelector('.episodes').getBoundingClientRect().top,
    actionsBottom:document.querySelector('.detail-actions').getBoundingClientRect().bottom,
    text:el.innerText
  })))
  assert.ok(left.top>left.actionsBottom&&left.bottom<left.episodesTop)
  for(const key of ['top','bottom','chosen','title'])approximate(left[key],right[key])
  assert.equal(left.text.split('English 5.1').length,2)
  assert.equal(right.text.split('English [CC]').length,2)
  await shot(page,'ui-series-languages')
})


test('Video tracks are offered only for alternate pictures and switch without a playback or language command',async t=>{
  const page=await launch(t,844,390,false,true)
  const button=name=>page.getByRole('button',{name,exact:true})
  const videos=[
    {id:4,name:'Video 1 · 640 × 360 · 24 fps',selected:true},
    {id:7,name:'Video 2 · 320 × 180 · 24 fps',selected:false},
    {id:9,name:'Video 3',selected:false,unsupported:true}
  ]
  const playing={...video(),state:'paused'}
  await patch(page,{video:{...playing,video:videos.slice(0,1)}})
  await button('Playback info').click()
  await page.getByRole('button',{name:'Controls',exact:true}).click()
  assert.equal(await button('Video track').count(),0)
  await patch(page,{video:{...playing,video:videos}})
  await button('Video track').click()
  const angles=page.getByRole('dialog',{name:'Video track'})
  await angles.waitFor()
  assert.equal(await button(videos[0].name).getAttribute('aria-pressed'),'true')
  assert.ok(await angles.getByRole('button',{name:/Video 3.*Unsupported/}).isDisabled())
  await shot(page,'ui-multi-video')
  await button(videos[0].name).click()
  assert.equal((await sent(page,'videoTrack')).length,0)
  await button('Playback info').click()
  await page.getByRole('button',{name:'Controls',exact:true}).click()
  await button('Video track').click()
  await button(videos[1].name).click()
  assert.deepEqual(await sent(page,'videoTrack'),[{action:'videoTrack',id:7,item:playing.id}])
  assert.equal(await angles.count(),0)
  for(const command of ['track','seek','play','pause','toggle'])assert.equal((await sent(page,command)).length,0)
})


test('Audio sync respects the decoder limit for cues, steps and keys while captions stay independent',async t=>{
  const page=await launch(t,844,390,false,true)
  const current=video()
  await patch(page,{device:{...host(false,true).device,audioDelayLimit:2000},video:current})
  await page.locator('.player').waitFor()
  await page.keyboard.press('a')
  await page.locator('summary').click()
  const stamp=async(name,ms)=>{
    await page.getByRole('button',{name,exact:true}).click()
    const {id,value}= (await sent(page,'cue')).at(-1)
    await patch(page,{cue:{request:value,id,stamp:[ms,1]}})
  }
  await stamp('Hear sound',1000)
  await stamp('See action',4000)
  const values=async action=>(await sent(page,action)).map(v=>v.value)
  assert.deepEqual(await values('audioDelay'),[2000])
  assert.equal(await page.getByText(/Applied/).count(),0)
  await patch(page,{video:{...current,audio_delay:2000}})
  await page.getByText('Device limit reached. Applied +2000 ms').waitFor()
  assert.ok(await page.getByRole('button',{name:'+50 ms',exact:true}).isDisabled())
  await page.getByRole('button',{name:'−50 ms',exact:true}).click()
  assert.deepEqual(await values('audioDelay'),[2000,1950])
  await page.keyboard.press('Escape')
  await patch(page,{video:{...current,audio_delay:-1980,delay:2000}})
  await page.keyboard.press('j')
  await page.keyboard.press('j')
  await page.keyboard.press('h')
  assert.deepEqual(await values('audioDelay'),[2000,1950,-2000,-2000])
  assert.deepEqual(await values('delay'),[2050])
  await patch(page,{device:{...host(false,true).device,audioDelayLimit:1200},video:{...current,audio_delay:1190}})
  await page.keyboard.press('k')
  assert.equal((await values('audioDelay')).at(-1),1200)
})

test('Hide controls after runs every full second from 1 to 10 and Never cancels pending hides',async t=>{
  const page=await launch(t)
  const values=Array.from({length:10},(_,i)=>(i+1)+(i?' seconds':' second')).concat('Never')
  const {settings}=host(false,false)
  const timeout={key:'hide',label:'Hide controls after',values,index:0}
  settings[0].settings.push(timeout)
  await page.clock.install({time:new Date('2025-01-01T00:00:00Z')})
  await page.clock.pauseAt(new Date('2025-01-01T00:01:00Z'))
  const shown=()=>page.locator('.player.shown').count()
  for(let n=1;n<=10;n++){
    timeout.index=n-1
    await patch(page,{settings,video:video()})
    await page.locator('.player.shown').waitFor({state:'attached'})
    await page.clock.fastForward(n*1000-1)
    assert.equal(await shown(),1,values[timeout.index])
    await page.clock.fastForward(1)
    await page.locator('.player.hidden').waitFor({state:'attached'})
  }
  timeout.index=0
  await patch(page,{settings})
  await page.locator('.player.shown').waitFor({state:'attached'})
  await page.clock.fastForward(950)
  timeout.index=10
  await patch(page,{settings})
  await page.clock.fastForward(30000)
  assert.equal(await shown(),1)
  assert.equal((await sent(page,'pause')).length,0)
})

test('Android playback info supports scrolling, full TV remote navigation and live measurements',async t=>{
  for(const tv of [true,false]){
    const page=await launch(t,tv?1280:812,tv?720:375,tv,!tv)
    const v={...video(),fps:60,info:[['Video','1920 × 1080 · video/hevc'],['Source frame rate','60.00 fps'],
      ['Source range','HDR10 · PQ'],['Source bit depth','10-bit'],['Video decoder','c2.hardware.hevc.decoder'],
      ['Frame timing','Original'],['Decoder transfer','PQ'],['Measured speed','1.00×'],['Current display','120.00 Hz'],
      ['Display HDR modes','Dolby Vision · HDR10 · HLG'],['Audio source','AAC  ·  6 ch'],['Audio decoder','c2.android.aac.decoder'],
      ['Audio sample rate','48000 Hz'],['Audio output','PCM'],['Render rate','59.95 fps'],['Rendered frames','900'],['Dropped frames','2'],['Skipped buffers','3']],lost:2}
    await patch(page,{video:v})
    const open=page.getByRole('button',{name:'Playback info',exact:true})
    if(tv){
      await open.focus()
      await page.keyboard.press('Enter')
    }else await open.tap()
    const dialog=page.getByRole('dialog',{name:'Playback info'})
    const toggle=dialog.locator('.details-toggle')
    await toggle.waitFor()
    assert.doesNotMatch(await dialog.innerText(),/59.95 fps/)
    assert.match(await dialog.innerText(),/60 fps/)
    if(tv){
      await page.keyboard.press('ArrowDown')
      await page.keyboard.press('Enter')
    }else await toggle.tap()
    await dialog.getByText('Current display').waitFor()
    assert.match(await dialog.innerText(),/59.95 fps/)
    const content=dialog.locator('.panel-content')
    await page.waitForTimeout(350)
    assert.ok(await content.evaluate(d=>d.scrollTop<=2))
    if(tv){
      assert.match(await page.locator('.stat:focus').innerText(),/Video/)
      for(let i=1;i<v.info.length;i++)await page.keyboard.press('ArrowDown')
      assert.match(await page.locator('.stat:focus').innerText(),/Skipped buffers/)
      await page.waitForTimeout(420)
    }else{
      const b=await content.boundingBox()
      const cdp=await page.context().newCDPSession(page)
      const touch=(type,y)=>cdp.send('Input.dispatchTouchEvent',{type,touchPoints:type==='touchEnd'?[]:[{x:b.x+b.width/2,y:b.y+y*b.height}]})
      await touch('touchStart',.8)
      for(let i=1;i<=9;i++)await touch('touchMove',.8-i*.07)
      await touch('touchEnd')
      await page.waitForTimeout(300)
    }
    const scrolled=await content.evaluate(d=>({scroll:d.scrollTop,pane:d.clientHeight,
      end:d.querySelector('.stat:last-child').getBoundingClientRect().bottom,
      edge:d.getBoundingClientRect().bottom,size:d.scrollHeight}))
    if(tv)assert.ok(scrolled.end<=scrolled.edge+1,JSON.stringify(scrolled))
    else assert.ok(scrolled.scroll>20,JSON.stringify(scrolled))
    await patch(page,{video:{...v,info:v.info.map(pair=>pair[0]==='Rendered frames'?[pair[0],'1500']:pair)}})
    assert.match(await dialog.innerText(),/1500/)
    assert.equal((await sent(page,'seek')).length,0)
    assert.equal((await sent(page,'toggle')).length,0)
    await page.close()
  }
})

test('Local Server shows private preview cards and supports pick, swipe, only, exclude and individual revocation',async t=>{
  for(const [width,height,tv,phone] of [[1380,780,false,false],[390,844,false,true],[1280,720,true,false]]){
    const page=await launch(t,width,height,tv,phone)
    await localPanel(page)
    const panel=page.getByRole('dialog',{name:'Local Server'})
    const role=name=>panel.getByRole('button',{name,exact:true})
    await panel.getByRole('button',{name:/Share a movie/}).click()
    assert.deepEqual(await sent(page,'serverPickFile'),[])
    assert.deepEqual(await sent(page,'serverPick'),[])
    await role('Browse files').click()
    assert.deepEqual(await sent(page,'serverPickFile'),[{action:'serverPickFile'}])
    const items=Array.from({length:10},(_,i)=>({...serverItems[0],title:'Movie '+(i+1),id:i+1,reviewId:90+i}))
    const review={role:'off',items,folders:[{id:5,name:'Screenings',count:10}]}
    await patch(page,{server:review})
    const strip=panel.locator('.review-track')
    await strip.locator('img[data-loaded]').first().waitFor()
    await page.waitForTimeout(360)
    assert.equal(await strip.locator('article').count(),10)
    assert.equal(await panel.evaluate(el=>el.scrollWidth<=el.clientWidth+1),true)
    assert.equal((await sent(page,'serverStart')).length,0)
    await shot(page,'review-strip-'+width)
    if(phone){
      const rect=await strip.locator('.review-frame').first().boundingBox()
      const cdp=await page.context().newCDPSession(page)
      const touch=(type,y=0)=>cdp.send('Input.dispatchTouchEvent',{type,touchPoints:type==='touchEnd'?[]:[{x:rect.x+50,y:rect.y+rect.height*.8-y}]})
      await touch('touchStart')
      for(let i=1;i<9;i++)await touch('touchMove',10*i)
      await touch('touchEnd')
    }else{
      await role('Exclude Movie 1').click()
    }
    assert.deepEqual(await sent(page,'serverExclude'),[{action:'serverExclude',id:90}])
    assert.equal((await sent(page,'serverOnly')).length,0)
    await patch(page,{server:{...review,items:items.slice(1)}})
    if(tv){
      await role('Only share Movie 2').focus()
      await page.keyboard.press('ArrowRight')
      await page.keyboard.press('Enter')
    }else await role('Only share Movie 3').click()
    assert.deepEqual(await sent(page,'serverOnly'),[{action:'serverOnly',id:92}])
    assert.equal((await sent(page,'play')).length,0)
    await patch(page,{server:{...review,items:[items[2]]}})
    await role('Start sharing').click()
    assert.deepEqual(await sent(page,'serverStart'),[{action:'serverStart'}])
    await patch(page,{server:{...review,role:'host',items:serverItems,folders:serverFolders,members:2,room:'ABCDEF'}})
    await role('Show files (2)').click()
    await role('Stop sharing Morning Walk').click()
    await role('Confirm removal').click()
    assert.deepEqual(await sent(page,'serverUnshare'),[{action:'serverUnshare',id:2}])
    assert.equal((await sent(page,'serverLeave')).length,0)
    await page.close()
  }
})

test('Genre rows and Local follow consent, preserve the timeline rules and open the right grid',async t=>{
  for(const [tv,phone] of [[false,false],[false,true],[true,false]]){
    const page=await launch(t,phone?390:1280,phone?844:720,tv,phone)
    const prefs=host(tv,phone).settings
    prefs[0].settings.find(s=>s.key==='online').index=1
    const group={key:'genreRows',label:'Group by genre',index:1,values:['Off','On']}
    prefs[0].settings.push(group)
    await patch(page,{settings:prefs})
    await patch(page,{posterMatch:{id:2,imdb:'tt1234567',year:'2026',genres:'Action, Drama, action'}})
    await patch(page,{posterMatch:{id:3,imdb:'tt1234568',genres:'Unknown'}})
    await patch(page,{posterMatch:{id:5,imdb:'tt1234569',genres:'N/A | Drama / Action'}})
    const rail=name=>page.locator('[data-rail="'+name+'"]')
    await rail('Drama').waitFor()
    assert.equal(await rail('Drama').locator('[data-poster="2"]').count(),0)
    assert.equal(await rail('Action').locator('[data-poster="5"]').count(),0)
    assert.equal(await rail('Drama').locator('[data-poster="5"]').count(),1)
    assert.equal(await rail('Local').locator('[data-poster="2"]').count(),0)
    assert.equal(await rail('Action').locator('[data-poster="2"]').count(),1)
    assert.equal(await rail('Local').locator('[data-poster="3"]').count(),1)
    assert.equal(await rail('Action').locator('.progress').count(),0)
    await rail('Action').getByText('See all').click()
    await page.locator('.collection .grid [data-poster="2"]').waitFor()
    assert.equal(await page.locator('.collection .grid .poster').count(),1)
    await page.keyboard.press('Escape')
    await rail('Drama').waitFor()
    group.index=0
    await patch(page,{settings:prefs})
    await rail('Local').locator('[data-poster="2"]').waitFor()
    assert.equal(await rail('Drama').count(),0)
    group.index=1
    await patch(page,{settings:prefs})
    await rail('Drama').waitFor()
    await page.evaluate(()=>window.dispatchEvent(new Event('offline')))
    await rail('Local').locator('[data-poster="2"]').waitFor()
    assert.equal(await rail('Drama').count(),0)
    await page.close()
  }
})
test('Next movie favours a sequel then a matching genre by release date without a random fallback',async t=>{
  const page=await launch(t)
  const movies=['Coast 2024','Other 2025','Coast 3 2027','Coast 2 2026','Before 2023','Quiet 2028','Sea 2025']
    .map((title,i)=>({...items[1],id:i+1,title}))
  const group={key:'nextMovie',label:'Play next movie',index:1,values:['Off','On']}
  const settings=[{name:'Playback',settings:[group,{key:'online',index:1,label:'Online',values:['Off','On']}]}]
  await patch(page,{settings,library:{items:movies,rows:movies.map((v,i)=>({entries:[i],current:i})),shelves:[]}})
  for(const v of movies){
    const year=v.title.slice(-4)
    await patch(page,{posterMatch:{id:v.id,imdb:'tt123456'+v.id,genres:v.id===6?'Comedy':'Drama',year,releaseDate:year+(v.id===7?'-01-01':'-10-01')}})
  }
  const queued=async id=>page.waitForFunction(i=>window.commands.filter(c=>c.action==='queueMovie').at(-1)?.target===i,id)
  await patch(page,{video:{...video(),time:1463000}})
  await queued(4)
  assert.equal(await page.locator('[data-next]').count(),0)
  assert.equal(await page.getByRole('button',{name:/next movie|next track|next video|next episode/i}).count(),0)
  await page.keyboard.press('n')
  assert.equal((await sent(page,'playNextMovie')).length,0)
  await patch(page,{video:{...video(),id:5}})
  await queued(1)
  await patch(page,{video:{...video(),id:2}})
  await queued(4)
  await patch(page,{video:{...video(),id:4}})
  await queued(3)
  group.index=0
  await patch(page,{settings})
  await queued(0)
  const count=(await sent(page,'queueMovie')).length
  group.index=1
  await patch(page,{settings,video:{...video(),id:6}})
  await patch(page,{video:{...video(),id:3}})
  await patch(page,{video:{...video(),id:1},party:{role:'host'}})
  await page.waitForTimeout(60)
  assert.equal((await sent(page,'queueMovie')).length,count)
})
test('Settings keeps the rounded search field and chosen group visible during rapid changes',async t=>{
  for(const [w,h,tv,phone,compat] of [[1280,720,false,false,false],[960,540,true,false,false],[390,844,false,true,false],[320,598,false,true,true]]){
    const data=sharingHost(tv,phone)
    data.settings.push({name:'Appearance',settings:[
      {key:'motion',label:'Motion',index:0,values:['Full','Reduced','Off']},
      {key:'smoothMotion',label:'Smooth animations',index:1,values:['Off','On']}]})
    const page=await launch(t,w,h,tv,phone,data,compat)
    await page.locator((phone?'.bottom-bar':'.navbar')+' [aria-label=Settings]').click()
    const panel=page.locator('.panel[aria-label=Settings]')
    const search=panel.getByRole('searchbox',{name:'Search settings'})
    await search.waitFor()
    await panel.evaluate(el=>Promise.all(el.getAnimations({subtree:true}).map(a=>a.finished.catch(()=>{}))))
    const original=await panel.boundingBox()
    const rounded=()=>search.evaluate(el=>{
      const css=getComputedStyle(el),box=el.getBoundingClientRect()
      return ['TopLeft','TopRight','BottomLeft','BottomRight'].every(c=>parseFloat(css['border'+c+'Radius'])>=box.height/2)
    })
    assert.equal(await rounded(),true)
    assert.equal(await panel.locator('.settings-group .setting-symbol[aria-hidden=true] svg').count(),4)
    const sw=panel.locator('[data-setting=previews]')
    assert.equal(await sw.locator('.toggle i').evaluate(el=>getComputedStyle(el).backgroundColor),'rgb(255, 255, 255)')
    await sw.click()
    assert.deepEqual((await sent(page,'setting')).at(-1),{action:'setting',key:'previews',index:0})
    const choose=async name=>panel.locator('.settings-group[aria-label="'+name+'"]').evaluate(b=>b.click())
    await choose('Audio')
    await page.waitForTimeout(60)
    await choose('Controls')
    await page.waitForTimeout(45)
    await choose('Appearance')
    await page.waitForFunction(()=>document.querySelectorAll('.settings-options').length===1&&
      !!document.querySelector('[aria-label=Appearance][aria-expanded=true]+.settings-options'))
    await page.waitForTimeout(425)
    const bounds=await panel.locator('.settings-group[aria-expanded=true]').evaluate(el=>{
      const list=el.closest('.panel-content'),search=list.querySelector('.setting-search').getBoundingClientRect()
      const button=el.getBoundingClientRect(),icon=el.querySelector('.setting-symbol').getBoundingClientRect()
      return [button.top-search.bottom, list.getBoundingClientRect().bottom-button.bottom,
        icon.top+icon.height/2-button.top-button.height/2,list.scrollWidth-list.clientWidth]
    })
    assert.ok(bounds[0]>=-1&&bounds[1]>=-1&&Math.abs(bounds[2])<1&&bounds[3]<=1,JSON.stringify(bounds))
    assert.deepEqual(await panel.boundingBox(),original)
    const list=panel.locator('.panel-content')
    await list.evaluate(el=>el.scrollTop=el.scrollHeight)
    await search.fill('on')
    await panel.locator('.setting-section h3').first().waitFor()
    assert.equal(await list.evaluate(el=>el.scrollTop),0)
    await list.evaluate(el=>el.scrollTop=el.scrollHeight)
    await search.fill('')
    await panel.locator('.settings-group').first().waitFor()
    assert.equal(await list.evaluate(el=>el.scrollTop),0)
    await search.fill('Animation')
    await panel.locator('.setting-section h3 .setting-symbol').first().waitFor()
    assert.equal(await rounded(),true)
    await search.fill('')
    await patch(page,{systemMotionOff:true})
    await page.waitForFunction(()=>document.documentElement.dataset.motion==='Off')
    await choose('Audio')
    await panel.locator('[data-setting=audioVisual]').waitFor()
    assert.equal(await panel.locator('.settings-options').evaluate(el=>el.getAnimations().length),0)
    await page.close()
  }
})

test('Settings search remains legible in Light and a Monochrome switch keeps a distinct thumb',async t=>{
  const data=host(false,true)
  const theme={key:'theme',label:'Theme',index:1,values:['Dark','Light','OLED Black','Monochrome']}
  data.settings.push({name:'Appearance',settings:[theme]})
  const page=await launch(t,390,844,false,true,data)
  await page.locator('.bottom-bar [aria-label=Settings]').click()
  const input=page.getByRole('searchbox',{name:'Search settings'})
  await input.focus()
  await input.evaluate(el=>Promise.all(el.getAnimations().map(a=>a.finished.catch(()=>{}))))
  assert.deepEqual(await input.evaluate(el=>[getComputedStyle(el).backgroundColor,getComputedStyle(el).color]),
    ['rgb(230, 231, 235)','rgb(23, 24, 28)'])
  theme.index=3
  await patch(page,{settings:data.settings})
  await page.waitForFunction(()=>document.documentElement.dataset.theme==='monochrome')
  const toggle=page.locator('.toggle.on').first()
  await toggle.evaluate(el=>Promise.all(el.getAnimations({subtree:true}).map(a=>a.finished.catch(()=>{}))))
  assert.deepEqual(await toggle.evaluate(el=>[getComputedStyle(el).backgroundColor,getComputedStyle(el.firstElementChild).backgroundColor]),
    ['rgb(255, 255, 255)','rgb(28, 28, 30)'])
})

test('Library scan and refresh show the shared loading ring only while work is pending',async t=>{
  for(const [w,h,tv,phone] of [[1280,720,false,false],[960,540,true,false],[360,720,false,true]]){
    const data=host(tv,phone)
    data.device.refreshLibrary=true
    data.device.clearLibrary=true
    const library=data.library
    data.library={items:[],rows:[],shelves:[]}
    data.scanningLibrary=true
    const page=await launch(t,w,h,tv,phone,data)
    const empty=page.locator('.empty-library')
    await empty.locator('.loading-ring').waitFor()
    assert.equal(await empty.locator('h1').innerText(),'Finding videos…')
    assert.equal(await empty.getByRole('button',{name:'Find videos'}).isDisabled(),true)
    await patch(page,{scanningLibrary:false})
    await empty.locator('.loading-ring').waitFor({state:'detached'})
    assert.equal(await empty.locator('h1').innerText(),'No video')
    await patch(page,{library,refreshingLibrary:true})
    await page.locator('.navbar .tool[aria-busy=true] .loading-ring').waitFor()
    await page.locator((phone?'.bottom-bar':'.navbar')+' [aria-label=Settings]').click()
    const actions=page.locator('.settings-actions')
    const refresh=actions.locator('[aria-busy=true]')
    await refresh.locator('.loading-ring').waitFor()
    assert.equal(await refresh.isDisabled(),true)
    assert.equal(await actions.getByRole('button',{name:'Clear library'}).isDisabled(),true)
    const gradients=await page.locator('svg.loading-ring').evaluateAll(rings=>rings.map(svg=>{
      const gradient=svg.querySelector('linearGradient')
      return gradient&&svg.querySelector('path').getAttribute('stroke')==='url(#'+gradient.id+')'?gradient.id:null
    }))
    assert.ok(gradients.length>=2&&gradients.every(Boolean))
    assert.equal(new Set(gradients).size,gradients.length)
    await patch(page,{refreshingLibrary:false})
    await actions.getByRole('button',{name:'Refresh library'}).waitFor()
    assert.equal(await actions.locator('.loading-ring').count(),0)
    assert.equal(await actions.getByRole('button',{name:'Clear library'}).isEnabled(),true)
    await patch(page,{scanningLibrary:true})
    await actions.getByRole('button',{name:'Find movies & series'}).locator('.loading-ring').waitFor()
    assert.ok(await actions.getByRole('button',{name:'Clear library'}).isDisabled())
    assert.ok(await actions.getByRole('button',{name:'Refresh library'}).isDisabled())
    await patch(page,{scanningLibrary:false})
    await actions.locator('.loading-ring').waitFor({state:'detached'})
    assert.ok(await actions.getByRole('button',{name:'Refresh library'}).isEnabled())
    await page.close()
  }
})

test('Settings sections simplify navigation and keep motion distinct from playback speed',async t=>{
  const page=await launch(t)
  const groups=[
    {name:'Home',settings:[{key:'genreRows',index:1,label:'Group by genre',values:['Off','On']}]},
    {name:'Appearance',settings:[
      {key:'motionSpeed',index:1,label:'Animation speed',values:['Slow','Normal','Fast']},
      {key:'smoothMotion',index:1,label:'Smooth animations',values:['Off','On']}]},
    {name:'Playback',settings:[{key:'nextMovie',index:1,label:'Play next movie',values:['Off','On']}]}
  ]
  await patch(page,{settings:groups})
  await page.locator('.navbar [aria-label=Settings]').click()
  await page.locator('[data-setting=genreRows]').waitFor()
  await page.getByRole('button',{name:'Appearance'}).click()
  await page.locator('[data-setting=motionSpeed]').click()
  await page.getByRole('button',{name:'Slow',exact:true}).click()
  assert.deepEqual((await sent(page,'setting')).at(-1),{action:'setting',key:'motionSpeed',index:0})
  groups[1].settings[0].index=0
  groups[1].settings[1].index=0
  await patch(page,{settings:groups})
  await page.waitForFunction(()=>document.documentElement.dataset.smooth==='off'&&document.documentElement.dataset.motionSpeed==='Slow')
  await page.getByRole('searchbox',{name:'Search settings'}).fill('next movie')
  await page.locator('[data-setting=nextMovie]').waitFor()
  assert.equal((await sent(page,'rate')).length,0)
})

test('Stream settings switch RAM and disk independently without opening a connection',async t=>{
  for(const [width,height,tv,phone] of [[1150,710,false,false],[390,844,false,true],[1280,720,true,false]]){
    const initial=structuredClone(host(tv,phone))
    initial.settings.push({name:'Stream',settings:[
      {key:'streamRam',index:1,label:'RAM cache',values:['Off','On']},
      {key:'streamDisk',index:0,label:'Disk cache',values:['Off','On']}]})
    const page=await launch(t,width,height,tv,phone,initial)
    await page.getByRole('button',{name:'Settings',exact:true}).first().click()
    await page.locator('.settings-group[aria-label=Stream]').click()
    for(const [key,index] of [['streamDisk',1],['streamRam',0]]){
      const toggle=page.locator('[data-setting='+key+']')
      assert.equal(await toggle.getAttribute('aria-checked'),String(!index))
      await toggle.click()
      assert.deepEqual((await sent(page,'setting')).at(-1),{action:'setting',key,index})
    }
    assert.deepEqual(await sent(page,'torrentPlayOnce'),[])
    assert.deepEqual(await sent(page,'streamLink'),[])
    await page.close()
  }
})

test('Stream links are submitted explicitly, stay private and cancel on every layout',async t=>{
  for(const [width,height,tv,phone] of [[1150,710,false,false],[390,844,false,true],[1280,720,true,false]]){
    const page=await launch(t,width,height,tv,phone)
    const button=name=>page.getByRole('button',{name,exact:true})
    await button('Stream').click()
    const input=page.getByLabel('Magnet link')
    assert.equal(await input.getAttribute('autocomplete'),'off')
    for(const invalid of ['https://media.example/movie.mp4','http://media.example/movie.torrent','file:///a.mkv','https://user@example.invalid/movie.mp4','data:,123','magnet:?xt=urn:btih:no']){
      await input.fill(invalid)
      assert.equal(await button('Open link').isEnabled(),false)
    }
    const url='magnet:?xt=urn:btih:'+'ef'.repeat(20)+'&tr=https://tracker.example/announce'
    await input.fill(url)
    assert.equal((await sent(page,'streamLink')).length,0)
    await button('Open link').click()
    assert.equal(await input.inputValue(),'')
    assert.deepEqual(await sent(page,'streamLink'),[{action:'streamLink',url}])
    await patch(page,{torrent:{pending:true,link:true}})
    await button('Cancel').click()
    assert.ok((await sent(page,'torrentClear')).length>0)
    await patch(page,{torrent:null})
    const bt='magnet:?xt=urn:btih:'+'ab'.repeat(20)
    for(const hash of [bt,'magnet:?xt=urn:btmh:1220'+'ab'.repeat(32),
      bt.replace('xt=','xt.1=')+'&amp;xt.2=urn:btmh:1220'+'cd'.repeat(32)]){
      await input.fill(hash)
      await button('Open link').click()
      await page.getByRole('region',{name:'Use this torrent without a proxy?'}).waitFor()
      assert.deepEqual(await sent(page,'magnetOnce'),[])
      await button('Cancel').click()
    }
    await input.fill('magnet:?xt=urn:btmh:1220'+'ab'.repeat(31))
    assert.equal(await button('Open link').isEnabled(),false)
    await input.fill(bt+'&tr=https://tracker.example/announce')
    assert.equal(await page.locator('.stream-page .stream-security,.stream-page .stream-lock').count(),0)
    await input.press('Enter')
    assert.equal((await sent(page,'streamLink')).length,2)
    assert.equal((await sent(page,'torrentPlay')).length,0)
    await patch(page,{torrent:{token:27,files:[{id:1,title:'Linked video',bytes:111000000}]}})
    await button('Play Linked video').click()
    assert.deepEqual(await sent(page,'torrentPlay'),[{action:'torrentPlay',token:27,id:1}])
    await page.close()
  }
})

test('Stream has a dedicated page with medium posters, reversible left swipe and right-swipe selection',async t=>{
  for(const [w,h,tv,phone,legacy] of [[1147,603],[1366,768],[1280,720,true],[960,540,true,false,true],
    [412,890,false,true],[360,640,false,true,true],[768,1024,false,true],[1024,768,false,true]]){
    const data=structuredClone(host(!!tv,!!phone))
    data.streamProxy={ready:false,only:false}
    data.library.items.forEach((v,i)=>{if(i<8)Object.assign(v,{stream:true,streamed:true,streamBytes:(224+i)*1e7})})
    const page=await launch(t,w,h,!!tv,!!phone,data,!!legacy)
    if(legacy)await withoutGrid(page)
    const tab=page.getByRole('button',{name:'Stream',exact:true})
    await tab.click()
    const panel=page.getByRole('main',{name:'Stream',exact:true})
    const history=panel.locator('.stream-history')
    await history.locator('img.art.loaded').first().waitFor()
    assert.equal(await tab.getAttribute('aria-current'),'page')
    assert.equal(await page.locator('.dimmer:visible,.hero:visible').count(),0)
    const m=await panel.evaluate(p=>{
      const r=p.getBoundingClientRect(),c=p.closest('.feed')
      const boxes=[...p.querySelectorAll('#stream-link,.stream-source .cta')].map(e=>e.getBoundingClientRect())
      const cover=p.querySelector('.stream-cover').getBoundingClientRect()
      return {top:r.top,left:r.left,right:r.right,dy:c.scrollTop,
        last:Math.max(...boxes.map(b=>b.bottom)),cover:cover.width,
        shift:Math.max(...boxes.map(b=>Math.abs(b.height-boxes[0].height)+(b.y===boxes[0].y?0:Math.abs(b.x-boxes[0].x)+Math.abs(b.width-boxes[0].width)))),
        overflow:c.scrollWidth-c.clientWidth}
    })
    const why=JSON.stringify({w,h,m})
    assert.ok(m.left>=6&&m.right<=w-6&&m.top>=6&&m.overflow<=1&&m.shift<=2&&m.dy<1&&m.cover>=60,why)
    assert.ok(m.last<=h-5,why)
    const layout=await history.locator('article').evaluateAll(rows=>rows.map(row=>{
      const box=sel=>row.querySelector(sel).getBoundingClientRect()
      const a=box('.stream-cover'),b=box('.stream-entry b'),c=box('.stream-size')
      return {ratio:a.width/a.height,textGap:b.top-a.bottom,left:b.x-a.x,rightGap:a.right-c.right,width:a.width,top:a.top}
    }))
    assert.ok(layout.length>=4&&layout.every(l=>Math.abs(l.ratio-2.05)<.03&&l.textGap>2&&l.textGap<=20&&
      Math.abs(l.left)<4&&Math.abs(l.rightGap)<=4&&l.width>=w*.18),JSON.stringify({w,layout}))
    if(!phone)assert.equal(layout.filter(l=>Math.abs(l.top-layout[0].top)<1).length,3)
    assert.equal(await history.locator('.stream-remove,.stream-continue').count(),0)
    assert.equal(await history.locator('.stream-size').first().innerText(),'2.24 GB')
    assert.equal(await panel.locator('#stream-link').getAttribute('placeholder'),'Magnet')
    await history.locator('.stream-entry').nth(1).focus()
    assert.ok(await history.locator('.stream-entry').nth(1).evaluate(b=>{
      const cover=b.querySelector('.stream-cover')
      return getComputedStyle(cover).borderRadius==='14px'&&getComputedStyle(cover,'::after').borderTopColor==='rgb(255, 255, 255)'&&getComputedStyle(b).outlineStyle==='none'
    }))
    const center=await panel.evaluate(el=>[el,...el.querySelectorAll('.stream-actions,.stream-saved')].map(node=>{
      const r=node.getBoundingClientRect()
      return {left:r.left,right:innerWidth-r.right}
    }))
    assert.ok(center.every(g=>Math.abs(g.left-g.right)<=1),JSON.stringify({w,center}))
    const geometry=await panel.evaluate(el=>{
      const rects=s=>Array.from(el.querySelectorAll(s),n=>n.getBoundingClientRect())
      const [input,a,b]=rects('.stream-actions #stream-link,.stream-actions .cta')
      const [first,second,third]=rects('.stream-saved article')
      const row=Math.abs(a.y-input.y)<1
      const gaps=row?[a.left-input.right,b.left-a.right]:[a.top-input.bottom,b.top-a.bottom]
      if(row&&Math.abs(first.top-third.top)<1)gaps.push(second.left-first.right,third.left-second.right)
      return {gaps,edges:[input.left,innerWidth-b.right,first.left],widths:[a.width,b.width],heights:[a.height,b.height,input.height]}
    })
    for(const group of Object.values(geometry)) assert.ok(Math.max(...group)-Math.min(...group)<=1,JSON.stringify({w,geometry}))
    await shot(page,'stream-form-'+w,300)
    // A two-line title should keep all sizes on a common baseline.
    const sizes=await history.locator('.stream-entry').evaluateAll(cards=>{
      const title=cards[0].querySelector('b'),original=title.textContent
      title.textContent='An exceptionally long movie title '.repeat(6)
      const positions=cards.map(card=>({
        top:card.querySelector('.stream-cover').getBoundingClientRect().top,
        base:card.querySelector('.stream-size').getBoundingClientRect().bottom
      }))
      title.textContent=original
      return positions
    })
    assert.ok(sizes.every(a=>sizes.every(b=>Math.abs(a.top-b.top)>1||Math.abs(a.base-b.base)<=1)),JSON.stringify({w,sizes}))
    const row=history.locator('article').nth(3)
    await row.scrollIntoViewIfNeeded()
    const swipe=async(dx,dy)=>{
      await row.evaluate(el=>el.scrollIntoView({block:'center',behavior:'instant'}))
      const place=await row.boundingBox()
      const x=Math.round(place.x+place.width*.61),y=Math.round(place.y+place.height*.5)
      if(phone){
        const session=await page.context().newCDPSession(page)
        const touch=(type,x,y)=>session.send('Input.dispatchTouchEvent',{type,touchPoints:type==='touchEnd'?[]:[{x,y}]})
        await touch('touchStart',x,y)
        for(let i=1;i<=6;i++)await touch('touchMove',x+dx*i/6,y+dy*i/6)
        await touch('touchEnd')
        await session.detach()
      }else{
        await page.mouse.move(x,y);await page.mouse.down()
        await page.mouse.move(x+dx,y+dy,{steps:6});await page.mouse.up()
      }
    }
    if(!phone){
      await swipe(-6,22)
      assert.equal(await history.locator('.stream-confirm').count(),0)
    }
    await swipe(-105,2)
    const undo=history.getByRole('button',{name:'Undo'})
    await undo.waitFor()
    assert.deepEqual(await sent(page,'forget'),[])
    assert.deepEqual(await sent(page,'play'),[])
    assert.ok(await row.evaluate(el=>el.scrollWidth-el.clientWidth<=1),why)
    await shot(page,'stream-swipe-'+w,410)
    await undo.click()
    assert.deepEqual(await sent(page,'forget'),[])
    await swipe(100,3)
    await history.locator('[data-selected]').waitFor()
    await row.locator('.stream-entry').waitFor()
    await history.locator('article').nth(2).locator('.stream-entry').click()
    assert.equal(await history.locator('[data-selected]').count(),2)
    const selection=await history.evaluate(async el=>{
      const head=el.querySelector('.stream-history-head'),feed=el.closest('.feed')
      const button=el.querySelector('.stream-check[aria-pressed=true]')
      await Promise.all(button.getAnimations().map(a=>a.finished.catch(()=>{})))
      const style=getComputedStyle(button)
      const swatch=document.createElement('span')
      swatch.style.backgroundColor='var(--red)'
      button.append(swatch)
      const matches=getComputedStyle(swatch).backgroundColor===style.backgroundColor
      swatch.remove()
      return {matches,top:head.getBoundingClientRect().top-feed.getBoundingClientRect().top}
    })
    assert.ok(selection.matches&&selection.top>=-1,JSON.stringify({w,h,selection}))
    await shot(page,'stream-select-'+w)
    await history.getByRole('button',{name:'Cancel',exact:true}).click()
    assert.deepEqual(await sent(page,'forget'),[])
    await history.getByRole('button',{name:'Select',exact:true}).click()
    await row.locator('.stream-entry').click()
    await history.getByRole('button',{name:'Remove',exact:true}).click()
    await undo.click()
    assert.deepEqual(await sent(page,'forget'),[])
    await page.close()
  }
})
test('Stream follows its visible destination on rotation without losing input',async t=>{
  for(const phone of [false,true]){
    const data=structuredClone(host(false,phone))
    data.streamProxy={ready:false,only:false}
    const page=await launch(t,1366,768,false,phone,data)
    await page.locator('.stream-destination:visible').click()
    const panel=page.getByRole('main',{name:'Stream',exact:true})
    const input=panel.locator('#stream-link')
    await input.fill('magnet:?xt=urn:btih:')
    await input.blur()
    for(const [width,height] of [[768,1366],[1366,768]]){
      await page.setViewportSize({width,height})
      await page.waitForFunction(()=>{
        const r=document.querySelector('#stream-link')?.closest('main')?.getBoundingClientRect()
        const a=[...document.querySelectorAll('.stream-destination')].find(el=>el.offsetWidth)
        return r&&a&&a.getAttribute('aria-current')==='page'&&r.left>=5&&r.top>=5&&r.right<=innerWidth-5
      },null,{timeout:4000})
      assert.equal(await input.inputValue(),'magnet:?xt=urn:btih:')
      await shot(page,'stream-rotate-'+(phone?'tablet-':'windows-')+width)
    }
    await page.close()
  }
})

test('Magnet entry accepts wrapped and numbered links, keeps the consent step and never leaks a stale grant',async t=>{
  const data=host(false,false)
  data.streamProxy={ready:false,only:false}
  const page=await launch(t,1280,720,false,false,data)
  await page.getByRole('button',{name:'Stream',exact:true}).click()
  const input=page.getByLabel('Magnet link')
  const hash='ab'.repeat(20)
  await input.fill('<magnet://?xt.1=urn:btih:'+hash+'&#38;tr.1=udp%3A%2F%2Ftracker.example%3A80>')
  await input.press('Enter')
  assert.deepEqual(await sent(page,'magnetOnce'),[])
  await page.getByRole('button',{name:'Allow once'}).click()
  assert.deepEqual(await sent(page,'magnetOnce'),[{action:'magnetOnce',
    url:'magnet:?xt=urn:btih:'+hash+'&tr=udp%3A%2F%2Ftracker.example%3A80'}])
  await patch(page,{torrent:{pending:true,link:true}})
  await patch(page,{torrent:{token:9,files:[{id:1,title:'Dawn',bytes:2000000}],once:true,peerOption:true}})
  await page.getByRole('button',{name:'Play Dawn'}).click()
  assert.deepEqual(await sent(page,'torrentPlayOnce'),[{action:'torrentPlayOnce',token:9,id:1}])
  assert.deepEqual(await sent(page,'torrentPlay'),[])
})
test('Stream history continues the exact video and offers the ordinary series and language controls',async t=>{
  for(const [w,h,tv,phone] of [[1280,720,false,false],[1280,720,true,false],[360,780,false,true]]){
    const page=await launch(t,w,h,tv,phone)
    const button=name=>page.getByRole('button',{name,exact:true})
    const list=items.map(v=>({...v,stream:v.episode!=null||v.id===4,streamed:v.id===1||v.id===4}))
    await patch(page,{library:{items:list,rows,shelves}})
    await page.locator('.stream-mark:visible').first().waitFor()
    await button('Stream').click()
    const history=page.getByRole('region',{name:'Stream history'})
    assert.equal(await history.locator('article').count(),2)
    assert.ok((await history.innerText()).includes('5:27'))
    assert.ok(await history.evaluate(node=>node.scrollWidth<=node.clientWidth+1))
    assert.equal((await sent(page,'play')).length,0)
    const review=token=>patch(page,{torrent:{token,savedId:1,peerOption:true,files:[{id:7,title:'Last Tide',bytes:2240000000}]}})
    const card=history.locator('[data-stream-id="1"] .stream-entry')
    await card.click()
    const popup=page.getByRole('dialog',{name:'Last Tide'})
    await popup.waitFor()
    assert.ok(await button('Cancel').evaluate(el=>el===document.activeElement))
    assert.deepEqual(await sent(page,'reviewStream'),[])
    await shot(page,'stream-review-'+(phone?'phone':tv?'tv':'desktop'),350)
    await button('Cancel').click()
    assert.deepEqual(await sent(page,'torrentPlay'),[])
    assert.deepEqual(await sent(page,'torrentPlayOnce'),[])
    await card.click()
    await button('With proxy').click()
    assert.deepEqual(await sent(page,'reviewStream'),[{action:'reviewStream',id:1}])
    await review(18)
    await page.waitForFunction(()=>window.commands.some(command=>command.action==='torrentPlay'))
    assert.deepEqual(await sent(page,'torrentPlay'),[{action:'torrentPlay',token:18,id:7}])
    await patch(page,{torrent:null})
    if(phone)await page.setViewportSize({width:h,height:w})
    await patch(page,{video:{...video(),torrent:true}})
    assert.equal(await button('Moments').count(),0)
    await button('Episodes').click()
    await page.locator('[data-episode="13"]').first().waitFor()
    await page.keyboard.press('Escape')
    await button('Audio & Subtitles').first().click()
    await page.getByText('Tamil',{exact:true}).first().waitFor()
    await page.getByText('Sinhala',{exact:true}).first().waitFor()
    await page.keyboard.press('Escape')
    await button('Close video').click()
    await patch(page,{video:null})
    if(phone)await page.setViewportSize({width:w,height:h})
    await button('Home').click()
    await page.locator('.scroller [data-poster="1"] .poster-face').first().click()
    await page.locator('.detail-copy .stream-mark').waitFor()
    await page.locator('.detail .stream-tracks-note').waitFor()
    await patch(page,{streams:streams()})
    await page.locator('.detail [data-track-card="audio"]').waitFor()
    await page.locator('.detail [data-track-card="subtitles"]').waitFor()
    await page.locator('.detail [data-episode="13"]').waitFor()
    assert.equal((await sent(page,'streamLink')).length,0)
    assert.equal((await sent(page,'torrentPlay')).length,1)
    await button('Close details').click()
    await button('Stream').click()
    await history.getByRole('button',{name:'Select',exact:true}).click()
    await button('Select Detour').click()
    assert.equal((await sent(page,'forget')).length,0)
    await history.getByRole('button',{name:'Remove',exact:true}).click()
    await button('Home').click()
    assert.deepEqual(await sent(page,'forget'),[{action:'forget',id:4}])
    await page.close()
  }
})

test('Continue Watching is Home-only and can hide an episode without forgetting the series',async t=>{
  for(const [w,h,tv,phone] of [[1366,768,false,false],[390,844,false,true],[1280,720,true,false]]){
    const page=await launch(t,w,h,tv,phone)
    const {library}=host(tv,phone)
    const catalog=structuredClone(library)
    catalog.items[12].finished=true
    catalog.items[15].position=29000
    catalog.rows[0].current=13
    await patch(page,{library:catalog})
    assert.equal(await page.locator('.navbar [aria-label="Continue Watching"]').count(),0)
    const shelf=page.locator('[data-rail="Continue Watching"]')
    await shelf.waitFor()
    const card=shelf.locator('[data-poster]').first()
    await card.hover()
    assert.equal(await card.getByRole('button',{name:/Remove .* from Continue Watching/}).count(),1)
    assert.equal((await sent(page,'forget')).length,0)
    assert.equal((await sent(page,'watching')).length,0)
    assert.equal(await page.getByRole('dialog',{name:'Watch history'}).count(),0)
    await page.close()
  }
})

test('Movies show only saved progress lines, including completed films',async t=>{
  const page=await launch(t)
  const catalog=structuredClone(host(false,false).library)
  catalog.items[1].finished=true
  await patch(page,{library:catalog})
  await page.locator('.top-tabs').getByText('Movies',{exact:true}).click()
  assert.equal(await page.locator('.grid .progress').count(),2)
  assert.equal(await page.locator('.grid [data-poster="2"] .progress i').evaluate(e=>e.style.width),'100%')
  assert.equal(await page.locator('.grid [data-poster="3"] .progress').count(),0)
  assert.equal(await page.locator('.grid .poster-copy span').count(),0)
  await page.locator('.grid [data-poster="4"] .poster-face').click()
  await page.locator('.detail-copy>.progress').waitFor()
})

test('Receive Cast starts exactly one requested video after pairing, including an immediate reply',async t=>{
  for(const [w,h,tv,phone] of [[1280,720,false,false],[390,844,false,true],[1280,720,true,false]]){
    const page=await launch(t,w,h,tv,phone)
    await patch(page,{party:{role:'off'},server:{role:'off'}})
    const btn=name=>page.getByRole('button',{name,exact:true}).first()
    await page.locator('.navbar [aria-label="Add video"],.navbar [aria-label="Add local video"]').first().click()
    assert.equal(await btn('Receive Cast').count(),0)
    assert.equal(await btn('Casting').count(),0)
    await page.getByRole('dialog',{name:'Add to library'}).waitFor()
    for(const name of ['Local Share','Local Server','Watch Party','Share','Cast'])
      assert.equal(await page.getByRole('dialog').getByRole('button',{name,exact:true}).count(),0)
    await page.keyboard.press('Escape')
    await page.locator('.navbar [aria-label="Cast"]').click()
    await page.getByRole('heading',{name:'Built-in Cast'}).waitFor()
    assert.deepEqual(await sent(page,'serverScan'),[])
    assert.deepEqual(await sent(page,'screenCast'),[])
    await btn('Receive Cast').click()
    await page.getByRole('dialog',{name:'Receive Cast'}).waitFor()
    assert.equal((await sent(page,'serverScan')).length,1)
    await patch(page,{server:{role:'off',rooms:['DEF456']}})
    const pin=page.getByRole('textbox',{name:'Server code'})
    await pin.fill('01020304')
    assert.deepEqual(await sent(page,'serverPlay'),[])
    await btn('Connect').click()
    assert.deepEqual(await sent(page,'serverJoin'),[{action:'serverJoin',room:'DEF456',code:'01020304'}])
    const server={role:'guest',room:'DEF456',items:[{id:94,castAt:0,title:'Sample',folder:'Cast',bytes:2500,audioOnly:false}]}
    await patch(page,{server})
    await page.getByRole('dialog',{name:'Receive Cast'}).waitFor({state:'hidden',timeout:3500})
    await patch(page,{server})
    assert.deepEqual(await page.evaluate(()=>window.tones.map(note=>note.hz)),[440,659.255,880])
    assert.deepEqual(await sent(page,'serverPlay'),[{action:'serverPlay',id:94}])
    assert.equal((await sent(page,'serverClear')).length,0)
    await page.close()
  }
})

test('Title reactions persist per title and restore the Netflix-style selection motion',async t=>{
  for(const [w,h,tv,phone] of [[1280,720,false,false],[390,844,false,true],[1280,720,true,false]]){
    const page=await launch(t,w,h,tv,phone)
    await page.getByRole('button',{name:'Details for Last Tide'}).click()
    await page.locator('.detail').waitFor()
    const like=page.locator('.reaction-like')
    const dislike=page.locator('.reaction-dislike')
    assert.equal(await like.getAttribute('aria-pressed'),'false')
    assert.equal(await dislike.getAttribute('aria-pressed'),'false')
    await like.click()
    assert.equal(await like.getAttribute('aria-pressed'),'true')
    assert.equal(await dislike.getAttribute('aria-pressed'),'false')
    assert.equal(await like.getAttribute('aria-label'),'Remove like')
    assert.equal(await page.evaluate(()=>localStorage.getItem('open-player:title-reaction:1')),'like')
    await dislike.click()
    assert.equal(await like.getAttribute('aria-pressed'),'false')
    assert.equal(await dislike.getAttribute('aria-pressed'),'true')
    assert.equal(await page.evaluate(()=>localStorage.getItem('open-player:title-reaction:1')),'dislike')
    await page.locator('.detail [aria-label="Close details"]').click()
    await page.getByRole('button',{name:'Details for Last Tide'}).click()
    await page.locator('.reaction-dislike[aria-pressed=true]').waitFor()
    await page.locator('.reaction-dislike').click()
    assert.equal(await page.evaluate(()=>localStorage.getItem('open-player:title-reaction:1')),null)
    await page.close()
  }
})

test('Cancelling Receive Cast clears stale discovery and keeps Cast available',async t=>{
  for(const [w,h,tv,phone] of [[1280,720,false,false],[390,844,false,true],[1280,720,true,false]]){
    const page=await launch(t,w,h,tv,phone)
    await patch(page,{party:{role:'off'},server:{role:'off'}})
    await page.locator('.navbar [aria-label="Cast"]').click()
    await page.getByRole('button',{name:'Receive Cast',exact:true}).click()
    const dialog=page.getByRole('dialog',{name:'Receive Cast'})
    await dialog.waitFor()
    assert.equal((await sent(page,'serverScan')).length,1)
    await patch(page,{server:{role:'off',rooms:[],message:'Shared titles unavailable',scanning:false}})
    await page.keyboard.press('Escape')
    assert.equal((await sent(page,'serverClear')).length,1)
    await patch(page,{server:{role:'off',rooms:[],message:'Shared titles unavailable',scanning:false}})
    await page.locator('.navbar [aria-label="Cast"]').waitFor()
    assert.equal(await page.locator('.navbar [aria-label="Cast"]').count(),1)
    // An empty guest catalogue can arrive just before the host disconnects.
    await patch(page,{server:{role:'guest',room:'DEF456',items:[]}})
    await page.locator('.navbar [aria-label="Cast"]').click()
    const cast=page.getByRole('dialog',{name:'Cast',exact:true})
    await cast.getByRole('button',{name:'Device Cast'}).waitFor()
    assert.equal((await sent(page,'serverLeave')).length,0)
    await cast.getByRole('button',{name:'Disconnect'}).click()
    assert.equal((await sent(page,'serverLeave')).length,1)
    await patch(page,{server:{role:'off'}})
    await cast.getByRole('button',{name:'Receive Cast'}).click()
    await dialog.waitFor()
    await page.close()
  }
})

test('Built-in Cast lines up the actions, icons and hints without clipping on narrow and wide displays',async t=>{
  for(const [w,h,tv,phone,compat] of [[1920,1080,false,false,false],[1280,720,false,false,false],[960,540,true,false,true],
    [1280,720,true,false,false],[854,480,true,false,true],[412,860,false,true,false],[320,568,false,true,true]]){
    const page=await launch(t,w,h,tv,phone,sharingHost(tv,phone),compat)
    await page.locator('.navbar [aria-label="Cast"]').click()
    await page.getByRole('button',{name:'Device Cast'}).waitFor()
    await shot(page,'cast-alignment-'+w+'-'+(tv?'tv':phone?'phone':'desktop'),420)
    const rows=await page.locator('.cast-menu .server-entry').evaluateAll(entries=>entries.map(b=>{
      const [icon,text,arrow]=Array.from(b.children).map(el=>el.getBoundingClientRect())
      const rect=b.getBoundingClientRect(),hint=b.querySelector('small')
      const line=parseFloat(getComputedStyle(hint).lineHeight)
      return {x:Math.round(text.x),icon:Math.round(icon.x+icon.width/2),arrow:Math.round(arrow.x+arrow.width/2),
        offset:Math.max(...[icon,text,arrow].map(el=>Math.abs(el.y+el.height/2-rect.y-rect.height/2))),
        h:rect.height,top:rect.top,bottom:rect.bottom,wrap:hint.getBoundingClientRect().height>line*1.4,overflow:b.scrollWidth>b.clientWidth+1}
    }))
    assert.equal(rows.length,3)
    for(const row of rows)assert.ok(row.top>=0&&row.bottom<=h&&row.offset<=1.1&&Math.abs(row.h-rows[0].h)<1.1&&
      ['x','icon','arrow'].every(k=>Math.abs(row[k]-rows[0][k])<=1)&&!row.wrap&&!row.overflow,JSON.stringify({w,h,rows}))
    await page.close()
  }
})

test('Built-in Cast searches poster cards and sends exactly the selected mode from Home',async t=>{
  for(const [w,h,tv,phone] of screenSizes){
    const suffix=tv?'tv':phone?'phone':'desktop'
    const page=await launch(t,w,h,tv,phone,sharingHost(tv,phone))
    const dialog=page.getByRole('dialog',{name:'Cast'})
    const btn=name=>dialog.getByRole('button',{name,exact:true})
    await page.locator('.navbar [aria-label="Cast"]').click()
    await btn('Device Cast').waitFor()
    await shot(page,'home-cast-destinations-'+suffix)
    await btn('Cast a title').click()
    const search=dialog.getByRole('textbox',{name:'Search your library'})
    await dialog.locator('.cast-library-card .art.loaded').first().waitFor()
    await shot(page,'home-cast-title-library-'+suffix,320)
    const layout=await dialog.locator('.cast-library').evaluate(root=>{
      const [first,second]=root.querySelectorAll('.cast-library-card')
      const input=root.querySelector('.server-search input')
      const rect=el=>{const r=el.getBoundingClientRect();return {left:r.left,right:r.right,top:r.top,bottom:r.bottom,width:r.width,height:r.height}}
      return {search:rect(input),first:rect(first),second:rect(second),art:rect(first.querySelector('.cast-library-art'))}
    })
    const diagnostic=JSON.stringify({w,h,suffix,layout})
    for(const card of [layout.first,layout.second]){
      assert.ok(Math.abs(card.left-layout.search.left)<1&&Math.abs(card.right-layout.search.right)<1,diagnostic)
    }
    assert.ok(layout.second.top>layout.first.bottom&&layout.art.width>layout.art.height&&layout.art.width>=layout.first.width*.9,diagnostic)
    await search.fill('Night Train')
    await dialog.locator('.cast-library-card').getByText('Night Train',{exact:true}).waitFor()
    assert.equal(await dialog.locator('.cast-library-card').count(),1)
    const card=btn('Night Train')
    await card.click()
    assert.deepEqual(await sent(page,'serverCastTitle'),[])
    const compact=dialog.locator('.title-cast')
    const poster=compact.locator('.title-picture')
    await poster.locator('.art.loaded').first().waitFor()
    assert.equal(await compact.locator(':scope > strong').textContent(),'Night Train')
    assert.equal(await compact.locator(':scope > small').textContent(),'Movie')
    await btn('Back').click()
    assert.equal(await search.inputValue(),'Night Train')
    assert.equal(await card.evaluate(el=>el===document.activeElement),true)
    await card.click()
    const equal=async name=>dialog.getByRole('group',{name}).locator('button').evaluateAll(buttons=>{
      const [a,b]=buttons
      return Math.abs(a.offsetWidth-b.offsetWidth)<=1&&a.offsetHeight===b.offsetHeight
    })
    assert.equal(await equal('Cast method'),true)
    const before=await poster.evaluate(el=>[el.offsetWidth,el.offsetHeight])
    await shot(page,'home-cast-method-'+suffix,300)
    await btn('Start casting').click()
    assert.deepEqual(await sent(page,'serverCastTitle'),[])
    await dialog.getByRole('heading',{name:'Cast mode'}).waitFor()
    assert.equal(await equal('Cast mode'),true)
    assert.deepEqual(await poster.evaluate(el=>[el.offsetWidth,el.offsetHeight]),before)
    assert.equal(await poster.getAttribute('data-preview'),'video')
    await poster.locator('.cast-art-camera').waitFor()
    await shot(page,'home-cast-video-'+suffix,300)
    const audio=btn('Audio only')
    const audioSupported=!tv&&!phone
    assert.equal(await audio.isEnabled(),audioSupported)
    if(audioSupported){
      await audio.focus()
      assert.equal(await poster.getAttribute('data-preview'),'audio')
      await poster.locator('.cast-art-note').waitFor()
      await shot(page,'home-cast-audio-'+suffix,300)
    }else await btn('Video & Audio').focus()
    await page.keyboard.press('Enter')
    assert.deepEqual(await sent(page,'serverCastTitle'),[{action:'serverCastTitle',id:3,...(audioSupported?{audioOnly:true}:{})}])
    for(const action of ['serverScan','screenCast','serverLeave','play','pause'])assert.deepEqual(await sent(page,action),[])
    await page.close()
  }
})

async function checkOverlaySize(dialog,context){
  const result=await dialog.evaluate(el=>{
    const {offsetWidth:w,offsetHeight:h}=el
    const area=w*h/(innerWidth*innerHeight)
    return {w,h,area,width:innerWidth,height:innerHeight}
  })
  assert.ok(result.w>0&&result.h>0&&result.area<=.50,context+' '+JSON.stringify(result))
}

async function checkOneView(dialog,context){
  await dialog.waitFor()
  await dialog.evaluate(async el=>{
    await Promise.all(el.getAnimations({subtree:true}).filter(a=>
      a.effect?.getComputedTiming().iterations===1).map(a=>a.finished.catch(()=>{})))
  })
  const clipped=await dialog.evaluate(el=>{
    const content=el.querySelector('.panel-content')
    const box=content.getBoundingClientRect()
    return Array.from(content.querySelectorAll('button,input,[role=button]')).filter(control=>{
      const r=control.getBoundingClientRect()
      return r.width&&r.height&&(r.top<box.top-1||r.bottom>box.bottom+1||
        r.left<box.left-1||r.right>box.right+1)
    }).map(b=>b.getAttribute('aria-label')||b.textContent)
  })
  assert.deepEqual(clipped,[],'Actions outside the menu '+context+' '+clipped.join(', '))
  assert.equal(await dialog.getByRole('button',{name:'Next page',exact:true}).count(),0,context)
}

test('Add, Share, Cast and a connected receiver keep every action in view',async t=>{
  for(const [w,h,tv,phone] of [[512,288,false,false],[568,320,false,true],[640,360,false,false],
    [844,390,false,true],[854,480,true,false],[1280,720,true,false],[1366,768,false,false]]){
    const data=sharingHost(tv,phone)
    data.device.refreshLibrary=true
    const page=await launch(t,w,h,tv,phone,data,tv&&w===854)
    const dialog=page.getByRole('dialog')
    const check=async label=>{
      await checkOneView(dialog,label+' '+w)
      await checkOverlaySize(dialog,label+' '+w)
    }
    for(const name of ['Add video','Share','Cast']){
      const trigger=page.locator('.navbar').getByRole('button',{name,exact:true})
      await trigger.click()
      await check(name)
      if(name==='Add video')assert.equal(await dialog.getByRole('button',{name:'Refresh library'}).count(),1)
      await page.keyboard.press('Escape')
      await dialog.waitFor({state:'hidden'})
    }
    await patch(page,{video:{...video(),state:'paused'},party:{role:'off'},server:{role:'off'}})
    await page.locator('.player button[aria-label=Cast]').click()
    const server={role:'host',room:'ABC123',castSourceId:1,members:0,
      items:[{id:1,castAt:325000,title:'Night Drive',bytes:1000,folder:'Cast',audioOnly:false}]}
    await patch(page,{server:{...server,code:'12345678'}})
    await dialog.locator('.cast-code').waitFor()
    await check('Pairing')
    for(const following of [0,1]){
      await patch(page,{server:{...server,following,members:1,devices:[1],syncDevices:[1]}})
      await dialog.getByRole('button',{name:following?'Watch independently':'Sync with Device 1'}).waitFor()
      await check('Connected '+following)
      await shot(page,'connected-'+following+'-'+w,90)
    }
    assert.deepEqual(await sent(page,'serverLeave'),[])
    await page.close()
  }
})

test('Compact playback actions fit without scrolling and long track lists have page buttons',async t=>{
  for(const [w,h,tv,phone] of [[512,288,false,false],[568,320,false,true],[854,480,true,false],[1280,720,true,false]]){
    const page=await launch(t,w,h,tv,phone,sharingHost(tv,phone),tv)
    const tracks=Array.from({length:21},(_,i)=>({id:i+1,name:'Language '+(i+1),selected:i===0}))
    await patch(page,{video:{...video(),id:4,state:'paused',audio:tracks},party:{role:'off'}})
    for(const name of ['Playback speed','Moments','Audio & Subtitles']){
      const trigger=page.locator('.transport').getByRole('button',{name,exact:true})
      await trigger.click()
      const popup=page.getByRole('dialog',{name,exact:true})
      await popup.waitFor()
      const label='compact-'+name.split(' ')[0].toLowerCase()+'-'+w
      await shot(page,label,470)
      await checkOverlaySize(popup,label)
      if(name!=='Audio & Subtitles')await checkOneView(popup,label)
      else{
        const column=popup.locator('.language-column').filter({hasText:'Language 21'})
        const seen=new Set()
        const previous=popup.getByRole('button',{name:'Previous page',exact:true})
        const next=popup.getByRole('button',{name:'Next page',exact:true})
        await next.waitFor()
        assert.equal(await previous.isDisabled(),true)
        for(let i=0;i<30;i++){
          const visible=await column.evaluate(el=>{
            const box=el.getBoundingClientRect()
            return Array.from(el.querySelectorAll('.language-choice')).filter(b=>{
              const r=b.getBoundingClientRect()
              return r.top>=box.top-1&&r.bottom<=box.bottom+1
            }).map(b=>Number(b.dataset.track))
          })
          for(const id of visible)seen.add(id)
          if(await next.isDisabled())break
          await next.click()
          await page.waitForTimeout(70)
        }
        assert.deepEqual([...seen],tracks.map(t=>t.id),label)
        assert.equal(await next.isDisabled(),true)
        await previous.click()
        await page.waitForTimeout(100)
        assert.equal(await next.isEnabled(),true)
        assert.deepEqual(await sent(page,'audio'),[])
      }
      await page.keyboard.press('Escape')
      await popup.waitFor({state:'hidden'})
    }
    await page.close()
  }
})

test('Playback popups follow their buttons, including the small Windows window',async t=>{
  for(const [w,h,tv,phone,compat] of [[512,288,false,false,false],[640,360,false,false,false],[1366,768,false,false,false],
    [844,390,false,true,false],[854,480,true,false,true],[1280,720,true,false,false]]){
    const page=await launch(t,w,h,tv,phone,sharingHost(tv,phone),compat)
    await patch(page,{video:{...video(),id:4,state:'paused'}})
    for(const name of ['Cast','Playback info','Playback speed','Audio & Subtitles']){
      const trigger=page.locator('.transport').getByRole('button',{name,exact:true})
      await trigger.waitFor()
      await page.waitForTimeout(470)
      const b=await trigger.boundingBox()
      if(tv){await trigger.focus();await page.keyboard.press('Enter')}
      else if(phone)await trigger.tap()
      else await trigger.click()
      const popup=page.getByRole('dialog',{name,exact:true})
      await popup.waitFor({timeout:4000})
      const metrics=await popup.evaluate(el=>{
        const [x,y]=getComputedStyle(el).transformOrigin.split(' ').map(parseFloat)
        return {x:x+el.offsetLeft,y:y+el.offsetTop,left:el.offsetLeft,top:el.offsetTop,
          w:el.offsetWidth,h:el.offsetHeight,edge:el.dataset.anchored}
      })
      const context=JSON.stringify({w,h,tv,name,b,metrics})
      await checkOverlaySize(popup,context)
      assert.ok(metrics.left>=0&&metrics.top>=0&&metrics.left+metrics.w<=w+1&&metrics.top+metrics.h<=h+1,context)
      assert.ok(Math.abs(metrics.x-b.x-b.width/2)<2&&Math.abs(metrics.y-b.y-b.height/2)<2,context)
      assert.equal(metrics.edge,b.y<h/2?'top':'bottom',context)
      if(name==='Cast'){
        await shot(page,'popup-cast-'+w,460)
        await checkOneView(popup,'Cast '+w)
        await popup.getByRole('button',{name:'Start casting'}).click()
        const listen=popup.getByRole('button',{name:'Audio only'})
        assert.equal(await listen.isEnabled(),!tv&&!phone)
        if(await listen.isEnabled())await listen.hover()
        const controls=await popup.evaluate(el=>{
          const box=el.querySelector('.panel-content').getBoundingClientRect()
          return Array.from(el.querySelectorAll('.panel-content button')).every(b=>
            b.getBoundingClientRect().top>=box.top-1&&b.getBoundingClientRect().bottom<=box.bottom+1)
        })
        assert.ok(controls,'Clipped cast action '+context)
      }
      await page.keyboard.press('Escape')
      await popup.waitFor({state:'hidden',timeout:3000})
      if(tv){
        await page.waitForTimeout(150)
        assert.equal(await page.evaluate(()=>document.activeElement?.getAttribute('aria-label')),name,context)
      }
    }
    assert.deepEqual(await sent(page,'serverCast'),[])
    await page.close()
  }
})

test('Saved stream sharing waits for source approval and an explicit hosting action',async t=>{
  for(const [menu,proxy] of [['Cast',false],['Watch Party',true]]){
    const data=structuredClone(sharingHost(false,false))
    Object.assign(data.library.items[3],{stream:true,streamed:true})
    data.streamProxy={ready:proxy}
    const page=await launch(t,1280,720,false,false,data)
    const btn=name=>page.getByRole('button',{name,exact:true})
    await page.locator('.scroller [data-poster="4"] .poster-face').first().click()
    if(menu==='Cast')await page.locator('.detail-head [aria-label="Cast"]').click()
    else{
      await page.locator('.detail [aria-label="Share"]').click()
      await btn('Watch Party').click()
    }
    await page.getByText(menu==='Cast'?'Play to cast':'Play for Watch Party',{exact:true}).click({timeout:5000})
    assert.deepEqual(await sent(page,'reviewStream'),[{action:'reviewStream',id:4}])
    if(!proxy)assert.deepEqual(await sent(page,'play'),[])
    const starting={...video(),id:4,torrent:true}
    await patch(page,{video:{...starting,state:'loading'}})
    await page.locator('.stream-opening').waitFor({timeout:5000})
    await patch(page,{video:starting})
    await page.locator('.player').getByRole('dialog',{name:menu}).waitFor({timeout:5000})
    for(const key of ['host','shareMoment','serverCastTitle','serverCast','serverShareTitle','screenCast'])assert.deepEqual(await sent(page,key),[])
    await page.keyboard.press('Escape')
    await patch(page,{video:{...starting,state:'paused'}})
    assert.equal(await page.locator('.player [role=dialog]').count(),0)
    await page.close()
  }
})

test('Playing streams offer paired Cast and a synced group without forwarding a link',async t=>{
  for(const [width,height,tv,phone,compat] of [[1400,826,false,false,false],[512,288,false,false,false],[640,360,false,false,false],[844,390,false,true,false],[854,480,true,false,true],[960,540,true,false,false]]){
    const initial=structuredClone(sharingHost(tv,phone))
    initial.library.items[0].stream=true
    const page=await launch(t,width,height,tv,phone,initial,compat)
    const player=page.locator('.player')
    const button=name=>page.getByRole('button',{name,exact:true})
    const active={...video(),torrent:true}
    await patch(page,{video:{...active,state:'loading'}})
    await page.locator('.stream-opening').waitFor()
    assert.equal(await player.locator('[aria-label="Cast"],[aria-label="Watch Party"]').count(),0)
    await patch(page,{video:active})
    await player.locator('[aria-label="Watch Party"]').waitFor()
    await player.locator('[aria-label="Cast"]').click()
    assert.equal(await button('Device Cast').isVisible(),true)
    assert.deepEqual(await sent(page,'serverCast'),[])
    await checkOverlaySize(player.getByRole('dialog',{name:'Cast'}),'Stream Cast')
    await shot(page,'stream-cast-'+width,450)
    await checkOneView(player.getByRole('dialog'),'Stream Cast '+width)
    const layout=await page.locator('.cast-controls .title-cast').evaluate(root=>{
      const rect=b=>b.getBoundingClientRect()
      const column=rect(root.closest('.panel-content'))
      const options=Array.from(root.querySelectorAll('.title-options button'))
      return {
        visible:Array.from(root.querySelectorAll('button')).every(b=>
          rect(b).top>=column.top-1&&rect(b).bottom<=column.bottom+1&&
          rect(b).left>=column.left-1&&rect(b).right<=column.right+1),
        consistent:options.length===2&&rect(options[0]).right<rect(options[1]).left&&
          options.every(b=>Math.abs(rect(b).width-rect(options[0]).width)<1&&
            rect(b).top===rect(options[0]).top&&rect(b).height===rect(options[0]).height&&b.scrollWidth<=b.clientWidth+1)
      }
    })
    assert.deepEqual(layout,{visible:true,consistent:true},'Cast controls at '+width)
    await button('Start casting').click()
    assert.equal(await button('Audio only').isDisabled(),true)
    assert.deepEqual(await sent(page,'serverCast'),[])
    await page.keyboard.press('Escape')
    await player.locator('[aria-label="Cast"]').click()
    await button('Start casting').click()
    await button('Video & Audio').click()
    assert.deepEqual((await sent(page,'serverCast')).at(-1),{action:'serverCast',id:1})
    await button('Back to cast methods').click()
    await page.locator('.cast-controls .cast-party').click()
    assert.equal(await button('Host this stream').isDisabled(),true)
    await button('Group chat').click()
    await checkOverlaySize(player.getByRole('dialog'),'Stream party')
    await shot(page,'stream-party-'+width,450)
    await checkOneView(player.getByRole('dialog'),'Stream party '+width)
    await button('Host this stream').click()
    assert.deepEqual(await sent(page,'shareMoment'),[{action:'shareMoment',id:1,position:327000,chat:true}])
    for(const name of ['discover','serverScan','join','torrentPlay','pause','seek','screenCast','host']){
      assert.deepEqual(await sent(page,name),[])
    }
    await patch(page,{party:{role:'host',title:'Test stream',members:0,room:'ABC123'}})
    await button('Stop sharing').waitFor()
    assert.equal(await player.locator('[aria-label="Cast"]').count(),0)
    await button('Stop sharing').click()
    await patch(page,{party:{role:'off'}})
    await player.locator('[aria-label="Watch Party"]').click()
    await button('Watch only').click()
    await button('Host this stream').click()
    assert.equal((await sent(page,'shareMoment')).at(-1).chat,false)
    await page.close()
  }
})

test('Cast respects mute and reduced motion, and ignores ordinary Local Share and cancelled pairing',async t=>{
  for(const mode of ['muted','reduced','local','cancelled']){
    const page=await launch(t,1280,720,true)
    if(mode==='reduced')await page.emulateMedia({reducedMotion:'reduce'})
    await patch(page,{video:{...video(),volume:mode==='muted'?0:55},server:{role:'off'},party:{role:'off'}})
    const btn=name=>page.getByRole('button',{name,exact:true})
    await btn('Cast').click()
    await btn('Start casting').click()
    await btn('Video & Audio').click()
    const media={id:1,title:'The Rain',bytes:21400,...(mode==='local'?{}:{castAt:0})}
    await patch(page,{server:mode==='cancelled'?{role:'off',message:'Cancelled'}:{role:'host',room:'D01A7C',castSourceId:1,items:[media],members:1}})
    await page.waitForTimeout(200)
    assert.equal(await page.locator('.cast-glow').count(),mode==='muted'?1:0,mode)
    assert.equal(await page.evaluate(()=>window.tones.length),mode==='reduced'?3:0,mode)
    await page.close()
  }
})

test('Cast publishes the current local ID and leaves pause-on-success to the native player',async t=>{
  for(const [width,height,tv,phone] of [[1280,720,false,false],[812,375,false,true],[1280,720,true,false]]){
    const page=await launch(t,width,height,tv,phone)
    const btn=name=>page.getByRole('button',{name,exact:true})
    await patch(page,{video:video(),server:{role:'off'},party:{role:'off'}})
    await btn('Cast').click()
    assert.equal((await sent(page,'serverCast')).length,0)
    await btn('Start casting').click()
    await btn('Video & Audio').click()
    assert.deepEqual(await sent(page,'serverCast'),[{action:'serverCast',id:1}])
    await patch(page,{server:{role:'off',connecting:true}})
    const server={role:'host',room:'D01A7C',castSourceId:1,code:'12345678',members:0,
      items:[{id:1,castAt:327000,title:'Last Tide · S1 E1',bytes:1215111,folder:'Cast',audioOnly:false}]}
    await patch(page,{server})
    await page.locator('.cast-flow').waitFor()
    const wave=await page.locator('.cast-flow').boundingBox()
    assert.ok(wave.width<=48&&wave.height<=48,'Cast feedback should stay inside the menu')
    await checkOverlaySize(page.getByRole('dialog'),'Cast connected')
    await shot(page,'cast-wave-'+(phone?'phone':tv?'tv':'desktop'),535)
    await page.locator('.cast-flow').waitFor({state:'detached'})
    await shot(page,'cast-send-'+(phone?'phone':tv?'tv':'desktop'),55)
    await btn('Keep watching').click()
    assert.equal(await page.locator('.cast-glow').count(),0)
    assert.equal(await page.evaluate(()=>window.tones.length),0)
    await patch(page,{video:{...video(),id:2},server:{...server,members:1,devices:[1],code:null}})
    const glow=page.locator('.cast-glow')
    await glow.waitFor()
    assert.equal(await glow.evaluate(el=>getComputedStyle(el).pointerEvents),'none')
    assert.equal(await glow.locator('i').count(),4)
    await shot(page,'cast-connected-'+(phone?'phone':tv?'tv':'desktop'),415)
    await patch(page,{server:{...server,members:1,devices:[1],code:null}})
    await glow.waitFor({state:'detached'})
    const notes=await page.evaluate(()=>window.tones.map(t=>[t.hz,t.time,t.end,t.envelope.peak]))
    assert.deepEqual(notes.map(t=>t[0]),[440,659.255,880])
    assert.ok(notes.every(([,start,end,peak])=>start>=0&&end-start<=.51&&peak>0&&peak<.033))
    await btn('Casting').click()
    await btn('Watch here').click()
    assert.equal((await sent(page,'play')).at(-1).id,1)
    assert.deepEqual(await page.evaluate(()=>window.commands.filter(c=>['serverLeave','stop','pause','seek','mediaPlaying'].includes(c.action))),[])
    await btn('Casting').click()
    await btn('Stop casting').click()
    assert.equal((await sent(page,'serverLeave')).length,1)
    assert.equal((await sent(page,'stop')).length,0)
    await page.close()
  }
})

test('Advanced picture and volume controls are opt-in and local to the current screen',async t=>{
  for(const [w,h,tv,phone] of [[1280,720,false,false],[812,375,false,true],[1280,720,true,false]]){
    const initial=structuredClone(host(tv,phone))
    const page=await launch(t,w,h,tv,phone,initial)
    const status={...video(),volumeLimit:200,lightAvailable:true}
    const btn=name=>page.getByRole('button',{name,exact:true})
    await patch(page,{video:status,party:{role:'off'},server:{role:'off'}})
    assert.equal(await btn('Brightness boost').count(),0)
    await btn('Volume').click()
    const volume=page.getByRole('slider',{name:'Video volume'})
    assert.equal(await volume.getAttribute('max'),'100')
    await btn('Volume').click()
    initial.settings.push({name:'Picture',settings:['advancedBrightness','boostSound'].map(key=>({key,index:1,label:key,values:['Off','On']}))})
    await patch(page,{settings:initial.settings})
    await btn('Volume').click()
    assert.equal(await volume.getAttribute('max'),'200')
    await volume.fill('200')
    assert.equal((await sent(page,'volume')).at(-1).value,200)
    await patch(page,{video:{...status,volume:200}})
    await shot(page,'boost-sound-'+(phone?'phone':tv?'tv':'desktop'),380)
    const bounds=await page.locator('.volume-rail').boundingBox()
    assert.ok(bounds.x>=0&&bounds.x+bounds.width<=w)
    await btn('Brightness boost').click()
    const slider=page.getByRole('slider',{name:'Brightness boost'})
    assert.equal(await slider.inputValue(),'100')
    assert.equal(await page.locator('.picture-light [role=switch]').count(),0)
    const lightDialog=page.getByRole('dialog',{name:'Brightness boost'})
    assert.ok((await lightDialog.boundingBox()).height<h*.48)
    await slider.fill('150')
    await page.waitForTimeout(80)
    assert.deepEqual((await sent(page,'pictureLight')).at(-1),{action:'pictureLight',value:150,id:1})
    await shot(page,'brightness-'+(phone?'phone':tv?'tv':'desktop'),600)
    await btn('Reset brightness to 100%').click()
    await page.waitForTimeout(80)
    assert.equal((await sent(page,'pictureLight')).at(-1).value,100)
    assert.deepEqual(await page.evaluate(()=>window.commands.filter(c=>['pause','stop','seek','partyControl','mediaPlaying'].includes(c.action))),[])
    await page.keyboard.press('Escape')
    await patch(page,{video:{...video(),volumeLimit:100,lightAvailable:false}})
    await btn('Volume').click()
    assert.equal(await volume.getAttribute('max'),'100')
    await page.close()
  }
})

test('Cinema speaker expands the volume slider without muting, seeking or pausing',async t=>{
  for(const tv of [false,true]){
    const page=await launch(t,1280,720,tv,false)
    await patch(page,{video:video()})
    const toggle=page.getByRole('button',{name:'Volume',exact:true})
    const slider=page.getByRole('slider',{name:'Video volume'})
    assert.equal(await toggle.getAttribute('aria-expanded'),'false')
    assert.equal(await slider.count(),0)
    const initial=await toggle.boundingBox()
    assert.ok(initial.y<130 && initial.x>640)
    assert.equal(await page.locator('.side-volume').count(),0)
    await toggle.hover()
    await toggle.evaluate(el=>Promise.all(el.getAnimations().map(a=>a.finished.catch(()=>{}))))
    assert.deepEqual(await toggle.boundingBox(),initial)
    await toggle.click()
    await slider.waitFor()
    assert.equal(await toggle.getAttribute('aria-expanded'),'true')
    assert.deepEqual(await toggle.boundingBox(),initial)
    const rail=await slider.boundingBox()
    assert.ok(rail.y<130&&rail.x+rail.width<initial.x)
    await shot(page,tv?'volume-tv':'volume-windows',380)
    await page.keyboard.press('ArrowUp')
    assert.equal((await sent(page,'volume')).at(-1).value,80)
    await page.keyboard.press('Escape')
    assert.equal(await toggle.getAttribute('aria-expanded'),'false')
    await toggle.click()
    await page.mouse.click(340,200)
    assert.equal(await toggle.getAttribute('aria-expanded'),'false')
    assert.deepEqual(await page.evaluate(()=>window.commands.filter(c=>['mute','seek','seekBy','pause','stop','mediaPlaying'].includes(c.action))),[])
    await page.close()
  }
})

test('Anchored player menus and opt-in pauses preserve manual pauses across desktop phone and TV',async t=>{
  for(const [w,h,tv,phone] of [[1536,800,false,false],[812,375,false,true],[1280,720,true,false]]){
    const page=await launch(t,w,h,tv,phone)
    const {settings}=host(tv,phone)
    const v=video(),paused={...v,state:'paused'}
    settings.push({name:'Auto pause',settings:['pauseMoments','pauseSpeed','pauseTracks','pauseEpisodes','pauseInfo']
      .map(key=>({key,label:key,values:['Off','On'],index:1}))})
    await patch(page,{video:v,settings})
    const button=name=>page.getByRole('button',{name,exact:true})
    for(const name of ['Moments','Playback speed','Audio & Subtitles','Playback info','Episodes']){
      const before=(await sent(page,'mediaPlaying')).length
      await page.waitForTimeout(430)
      const origin=await button(name).boundingBox()
      await button(name).click()
      await page.waitForFunction(n=>window.commands.filter(c=>c.action==='mediaPlaying').length>n,before)
      assert.deepEqual((await sent(page,'mediaPlaying')).at(-1),{action:'mediaPlaying',value:false,id:1})
      await patch(page,{video:paused})
      assert.equal(await page.locator('.transport-center .skip:visible').count(),0)
      if(name==='Moments'||name==='Playback speed'||name==='Audio & Subtitles'){
        const dialog=page.getByRole('dialog',{name,exact:true})
        await page.waitForTimeout(430)
        const box=await dialog.boundingBox()
        const [x,y]=await dialog.evaluate(el=>getComputedStyle(el).transformOrigin.split(' ').map(parseFloat))
        const context=JSON.stringify({name,box,x,y,origin,w,h})
        assert.ok(Math.abs(box.x+x-origin.x-origin.width/2)<2&&Math.abs(box.y+y-origin.y-origin.height/2)<2,context)
        assert.ok(box.x>=0&&box.y>=0&&box.x+box.width<=w+1&&box.y+box.height<=h+1,context)
      }
      await page.keyboard.press('Escape')
      await page.waitForFunction(n=>window.commands.filter(c=>c.action==='mediaPlaying').length===n+2,before)
      assert.deepEqual((await sent(page,'mediaPlaying')).at(-1),{action:'mediaPlaying',value:true,id:1})
      assert.equal(await page.locator('.pause-title,.transport-flash').count(),0)
      await patch(page,{video:v})
    }
    await patch(page,{video:paused})
    const before=(await sent(page,'mediaPlaying')).length
    await button('Moments').click()
    await page.keyboard.press('Escape')
    assert.equal((await sent(page,'mediaPlaying')).length,before)
    await page.locator('.pause-title').waitFor()
    await page.close()
  }
})

test('Phone auto pause only engages on a new explicit controls preference',async t=>{
  const initial=host(false,true)
  initial.settings[0].settings.push(
    {key:'pausePhoneControls',label:'Player controls',index:1,values:['Off','On']},
    {key:'hide',label:'Hide controls after',index:0,values:['Never']},
    {key:'doubleTap',label:'Double tap to skip',index:0,values:['Off','On']})
  const page=await launch(t,812,375,false,true,initial)
  await patch(page,{video:video()})
  await page.locator('.player.shown').waitFor()
  const tap=()=>page.touchscreen.tap(584,118)
  await tap()
  await page.locator('.player.hidden').waitFor()
  await tap()
  await page.waitForFunction(()=>window.commands.some(c=>c.action==='mediaPlaying'&&!c.value))
  await patch(page,{video:{...video(),state:'paused'}})
  await tap()
  await page.waitForFunction(()=>window.commands.some(c=>c.action==='mediaPlaying'&&c.value))
  assert.deepEqual((await sent(page,'mediaPlaying')).map(c=>c.value),[false,true])
})

test('Phone taps only toggle controls, even with earlier auto pause settings or mouse input',async t=>{
  const initial=host(false,true)
  initial.settings[0].settings.push(
    {key:'pauseControls',label:'Player controls',index:1,values:['Off','On']},
    {key:'hide',label:'Hide controls after',index:0,values:['Never']},
    {key:'doubleTap',label:'Double tap to skip',index:1,values:['Off','On']})
  const page=await launch(t,812,375,false,true,initial)
  await patch(page,{video:video()})
  const visible=()=>page.locator('.player.shown').waitFor()
  const hidden=()=>page.locator('.player.hidden').waitFor()
  const tap=()=>page.touchscreen.tap(584,118)
  await visible()
  await tap()
  await hidden()
  await tap()
  await visible()
  assert.deepEqual(await sent(page,'mediaPlaying'),[])
  await page.mouse.click(584,118)
  await hidden()
  assert.deepEqual(await sent(page,'pause'),[])
  await tap()
  await tap()
  await page.waitForFunction(()=>window.commands.some(c=>c.action==='seekBy'))
  assert.deepEqual((await sent(page,'seekBy')).map(c=>c.value),[10000])
  await visible()
  await page.waitForTimeout(320)
  assert.deepEqual(await sent(page,'mediaPlaying'),[])
  assert.deepEqual(await sent(page,'pause'),[])
  const touch=await page.context().newCDPSession(page)
  try{
    await touch.send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[{x:584,y:118}]})
    await page.waitForFunction(()=>window.commands.some(c=>c.action==='boost'&&c.value))
    await touch.send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]})
    await page.waitForFunction(()=>window.commands.some(c=>c.action==='boost'&&!c.value))
  }finally{await touch.detach()}
  assert.deepEqual((await sent(page,'boost')).map(c=>c.value),[true,false])
  assert.deepEqual(await sent(page,'pause'),[])
  await page.getByRole('button',{name:'Pause',exact:true}).tap()
  assert.equal((await sent(page,'pause')).length,1)
  await patch(page,{video:{...video(),state:'paused'}})
  await tap()
  await hidden()
  await tap()
  await visible()
  assert.equal((await sent(page,'pause')).length,1)
  assert.deepEqual(await sent(page,'mediaPlaying'),[])
})

test('Older TV WebViews leave space between Stream focus and Share at compact widths',async t=>{
  if(!existsSync(join(build,'compat','app.js')))return t.skip('Build with --android first')
  const css=(await readFile(join(build,'compat','app.css'),'utf8'))
    .replace(/@supports\s+not\s+\(aspect-ratio:\s*1\)/g,'@media all')
    .replace(/([;{]\s*)(?:row-|column-)?gap:\s*[^;{}]+(?=[;}])/g,'$1gap:unused')
  for(const large of [true,false]){
    const data=sharingHost(true,false)
    if(large)data.settings[0].settings.push({key:'interfaceSize',label:'Text size',index:2,values:['Default','Small','Large']})
    const page=await launch(t,626,352,true,false,data,true)
    await page.route(originUrl+'app.css',r=>r.fulfill({contentType:'text/css',body:css}))
    await page.reload()
    await page.emulateMedia({reducedMotion:'reduce'})
    const movies=page.locator('.navbar .top-tabs').getByRole('button',{name:'Movies',exact:true})
    const stream=page.locator('.navbar .stream-destination')
    await stream.waitFor()
    // Let Home place its initial remote focus before moving to Movies.
    await page.waitForFunction(()=>document.activeElement?.closest('.app'))
    for(const width of [626,633,640,720,820,821,830,960,980,981,1280,512,625]){
      await page.setViewportSize({width,height:Math.round(width*9/16)})
      await page.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))))
      await movies.focus()
      await page.keyboard.press('ArrowRight')
      const box=await stream.evaluate(async button=>{
        await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))
        const share=document.querySelector('.navbar .trailing [aria-label="Share"]')
        const item=button.getBoundingClientRect(),icon=share.querySelector('svg').getBoundingClientRect()
        const label=document.createRange()
        label.selectNodeContents(button)
        const text=label.getBoundingClientRect(),style=getComputedStyle(button)
        const ring=Math.max(0,parseFloat(style.outlineWidth)+parseFloat(style.outlineOffset))
        return {focused:document.activeElement===button,buttonGap:share.getBoundingClientRect().left-item.right,
          iconGap:icon.left-item.right-ring,
          readable:document.elementFromPoint(text.right-1,(text.top+text.bottom)/2)?.closest('button')===button}
      })
      assert.ok(box.focused&&box.readable&&box.buttonGap>=0&&box.iconGap>=1,JSON.stringify({large,width,box}))
    }
    await page.close()
  }
})

test('Search selection is centred behind its icon and clears Home on hover',async t=>{
  for(const [width,height,tv,compat] of [[1918,1018,false,false],[1280,720,true,false],[960,540,true,true]]){
    const data=sharingHost(tv,false)
    data.settings[0].settings.push({key:'accent',label:'Accent colour',index:1,values:['Red','#ED722E']})
    const page=await launch(t,width,height,tv,false,data,compat)
    const row=page.locator('.navbar .top-tabs')
    const tab=name=>row.getByRole('button',{name,exact:true})
    for(const [name,next] of [['Search','Home'],['Home','Shows'],['Shows','Movies'],['Movies','Stream'],['Search','Home']]){
      await tab(name).click()
      await tab(next).hover()
      await row.locator('[aria-current=page]').waitFor()
      const geometry=await row.evaluate(async bar=>{
        await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))
        await Promise.all(bar.getAnimations({subtree:true}).filter(a=>a.effect?.getTiming().iterations!==Infinity)
          .map(a=>a.finished.catch(()=>{})))
        const selected=bar.querySelector('[aria-current=page]')
        const button=selected.getBoundingClientRect()
        const glyph=(selected.querySelector('svg')||selected).getBoundingClientRect()
        const row=bar.getBoundingClientRect()
        const css=getComputedStyle(bar,'::before')
        const transform=new DOMMatrixReadOnly(css.transform)
        const w=parseFloat(css.width),h=parseFloat(css.height)
        const left=row.left+transform.m41-bar.scrollLeft
        const top=row.top+parseFloat(css.top)+transform.m42
        const hovered=bar.querySelector('button:hover').getBoundingClientRect()
        return {left,top,w,h,button:button.toJSON(),gap:hovered.left-left-w,
          dx:left+w/2-glyph.left-glyph.width/2,dy:top+h/2-glyph.top-glyph.height/2,
          colour:css.backgroundColor,selected:selected.getAttribute('aria-label')||selected.textContent}
      })
      const detail=JSON.stringify({width,name,geometry})
      assert.equal(geometry.selected,name,detail)
      assert.ok(Math.abs(geometry.dx)<1&&Math.abs(geometry.dy)<1&&geometry.gap>0,detail)
      assert.ok(Math.abs(geometry.w-geometry.button.width)<1&&Math.abs(geometry.h-geometry.button.height)<1,detail)
      assert.equal(geometry.colour,'rgb(237, 114, 46)',detail)
      if(evidence){
        const b=await row.boundingBox()
        await page.screenshot({path:join(evidence,'nav-'+width+'-'+name+'.png'),
          clip:{x:b.x-14,y:b.y-9,width:b.width+28,height:b.height+18}})
      }
    }
    await page.mouse.move(2,height-2)
    await tab('Search').focus()
    for(const [key,target] of [['ArrowRight','Home'],['ArrowLeft','Search']]){
      await page.keyboard.press(key)
      const remote=await tab(target).evaluate(el=>{
        const css=getComputedStyle(el)
        return {focused:document.activeElement===el,inside:css.boxShadow.includes('inset'),
          outside:parseFloat(css.outlineWidth)+parseFloat(css.outlineOffset)}
      })
      assert.ok(remote.focused&&remote.inside&&remote.outside<=0,JSON.stringify({width,target,remote}))
    }
    await page.close()
  }
})

test('The navigation stays aligned across empty Home, categories, search and the first import',async t=>{
  for(const [tv,phone,compat,sizes] of [
    [false,false,false,[[626,350],[640,360],[760,480],[821,500],[854,480],[960,540],[1024,576],[1400,840],[1920,1080],[1920,560]]],
    [true,false,false,[[960,540],[1280,720],[1920,1080]]],
    [true,false,true,[[854,480],[960,540],[1280,720]]],
    [false,true,false,[[320,568],[360,740],[412,890]]],
    [false,true,true,[[360,740]]],
  ]){
    const data=sharingHost(tv,phone)
    const populated=data.library,empty={items:[],rows:[],shelves:[]}
    data.library=empty
    const page=await launch(t,...sizes[0],tv,phone,data,compat)
    await page.emulateMedia({reducedMotion:'reduce'})
    const bar=page.locator('.navbar')
    const measure=()=>bar.evaluate(async el=>{
      await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))
      const buttons=Array.from(el.querySelectorAll('button')).filter(b=>b.offsetWidth)
      return buttons.map(b=>{
        const {left,top,width,height}=b.getBoundingClientRect()
        return {name:b.getAttribute('aria-label')||b.textContent,x:left+width/2,y:top+height/2,width,height}
      })
    })
    for(const [width,height] of sizes){
      await page.setViewportSize({width,height})
      await page.locator('.empty-home').waitFor()
      const start=await measure()
      const stable=buttons=>phone?buttons.filter(b=>['Add local video','Cast'].includes(b.name)):buttons
      assert.ok(stable(start).length>=(phone?2:9))
      const verify=async()=>{
        const current=await measure()
        const context=JSON.stringify({tv,phone,compat,width,height,current})
        assert.deepEqual(stable(current),stable(start),context)
        if(phone){
          assert.equal(await page.locator('.browse-page [aria-label=Share]:visible').count(),1,context)
          assert.equal(current.filter(b=>b.name==='Share').length,1,context)
          assert.equal(await page.locator('.hero [aria-label=Share]').count(),0,context)
        }
        for(const [i,b] of current.entries()){
          assert.ok(Math.abs(b.y-current[0].y)<1,context)
          assert.ok(b.x-b.width/2>=0&&b.x+b.width/2<=width&&b.y>=b.height/2,context)
          if(i)assert.ok(b.x-b.width/2>=current[i-1].x+current[i-1].width/2-.1,context)
        }
        if(!phone){
          const box=await bar.locator('.top-tabs').boundingBox()
          assert.ok(Math.abs(box.x+box.width/2-width/2)<1,context)
          const strip=current.filter(b=>['Search','Home','Shows','Movies','Stream'].includes(b.name))
          assert.equal(strip.length,5)
          const pitch=strip[1].x-strip[0].x
          for(const [i,b] of strip.entries()){
            assert.ok(Math.abs(b.x-strip[0].x-i*pitch)<.25,context)
            assert.equal(b.width,strip[1].width,context)
            assert.equal(b.height,strip[1].height,context)
          }
          assert.ok(await bar.locator('.top-tabs button').evaluateAll(buttons=>
            buttons.every(b=>b.scrollWidth<=b.clientWidth)),context)
        }
      }
      await verify()
      for(const name of phone?['Search','Home']:['Shows','Movies','Search','Home']){
        const menu=page.locator(phone?'.bottom-bar':'.top-tabs')
        await menu.getByRole('button',{name,exact:true}).evaluate(b=>b.click())
        await verify()
      }
      await patch(page,{library:populated})
      await page.locator('.hero').waitFor()
      await verify()
      await patch(page,{library:empty})
    }
    await page.close()
  }
})

test('Empty Home centres the three source actions across the app and switches back to the library',async t=>{
  for(const [tv,phone,home] of [[false,false,0],[true,false,0],[false,true,0],[false,true,1]]){
    const data=structuredClone(sharingHost(tv,phone))
    const populated=data.library
    data.library={items:[],rows:[],shelves:[]}
    data.settings[0].settings.find(s=>s.key==='home').index=home
    const page=await launch(t,phone?360:960,phone?720:540,tv,phone,data)
    const empty=page.locator('.empty-home')
    await empty.getByRole('heading',{name:'No video'}).waitFor()
    await empty.evaluate(el=>Promise.all(el.getAnimations({subtree:true})
      .filter(a=>Number.isFinite(a.effect?.getComputedTiming().endTime)).map(a=>a.finished.catch(()=>{}))))
    assert.equal(await empty.locator('.hero,img').count(),0)
    assert.equal(await empty.locator('svg.empty-frames:visible').count(),1)
    for(const label of ['Share','Cast','Settings']){
      assert.equal(await page.locator((phone&&label==='Settings'?'.bottom-bar ':'.navbar ')+'[aria-label="'+label+'"]').count(),1)
    }
    if(!phone)await page.setViewportSize({width:1318,height:729})
    await shot(page,'empty-oled-'+(tv?'tv':phone?'mobile-'+home:'windows'),60)
    assert.deepEqual(await empty.locator('button').allTextContents(),['Find videos','Search videos','Stream'])
    assert.equal(await page.locator('.mobile-title.full-title:visible').getByText('Open Player',{exact:true}).count(),0)
    for(const [width,height] of phone?[[320,568],[360,720],[412,915],[768,1024]]:[[854,480],[1280,720],[1920,1080]]){
      await page.setViewportSize({width,height})
      const box=await empty.locator('section').boundingBox()
      assert.ok(Math.abs(box.y+box.height/2-height/2)<5,JSON.stringify({width,height,box}))
      const rects=await empty.locator('button').evaluateAll(buttons=>buttons.map(b=>b.getBoundingClientRect().toJSON()))
      assert.ok(rects.every(r=>r.left>width*.04&&r.right<width*.96&&r.top>height*.1&&r.bottom<height*.9),JSON.stringify(rects))
      assert.equal(await empty.evaluate(f=>f.scrollHeight-f.clientHeight),0)
      assert.equal(await empty.evaluate(el=>getComputedStyle(el).backgroundColor),'rgb(0, 0, 0)')
    }
    const start=empty.locator('[data-start]')
    const search=empty.getByRole('button',{name:'Search videos'})
    if(tv){
      await start.focus()
      await page.keyboard.press('ArrowRight')
      assert.equal(await search.evaluate(b=>b===document.activeElement),true)
      await page.keyboard.press('Enter')
      await page.keyboard.press('ArrowLeft')
      await page.keyboard.press('Enter')
    }else{
      await start.click()
      await search.click()
    }
    assert.equal((await sent(page,'scan')).length,1)
    assert.equal((await sent(page,'open')).length,1)
    await empty.getByRole('button',{name:'Stream'}).click()
    await page.locator('.torrent-picker').waitFor()
    await page.keyboard.press('Escape')
    await patch(page,{library:populated})
    await page.locator('.hero').waitFor()
    assert.equal(await empty.count(),0)
    await patch(page,{library:data.library})
    await empty.waitFor()
    await page.close()
  }
})

test('Missing local, series and stream posters use a fitted logo only until artwork loads',async t=>{
  const data=structuredClone(host(false,false))
  data.library={items:[],rows:[],shelves:[]}
  const page=await launch(t,1280,720,false,false,data)
  const library=structuredClone(host(false,false).library)
  library.items[3].stream=true
  library.items[3].streamed=true
  await page.getByRole('button',{name:'Movies',exact:true}).first().click()
  await page.route('**/art/*/card',route=>route.fulfill({status:404,body:''}))
  await patch(page,{library})
  const movie=page.locator('.grid [data-poster="2"]')
  const stream=page.locator('.grid [data-poster="4"]')
  await movie.locator('.art[hidden]').waitFor({state:'attached'})
  for(const card of [movie,stream]){
    const logo=card.locator('.poster-fallback .cover-mark')
    await logo.waitFor()
    const box=await logo.boundingBox(),frame=await card.locator('.poster-surface').boundingBox()
    assert.ok(box.width>10&&box.height>10&&box.width<frame.width*.6&&box.height<frame.height*.6)
    assert.ok(Math.abs(box.x+box.width/2-frame.x-frame.width/2)<1)
    assert.ok(Math.abs(box.y+box.height/2-frame.y-frame.height*.465)<1)
    assert.equal(await logo.evaluate(mark=>getComputedStyle(mark.parentElement).backgroundColor),'rgb(255, 121, 0)')
    assert.equal(await logo.evaluate(mark=>getComputedStyle(mark).fill),'rgb(0, 0, 0)')
  }
  await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'online',index:1})))
  await patch(page,{facts:{id:2,detail:{...richMovie,id:'tt1234568'}}})
  await movie.locator('.matched-art.loaded').waitFor()
  await movie.locator('.poster-fallback').waitFor({state:'hidden'})
  assert.equal(await stream.locator('.poster-fallback').isVisible(),true)
  await page.getByRole('button',{name:'Shows',exact:true}).first().click()
  await page.locator('.grid .poster-fallback').first().waitFor()
  assert.equal((await sent(page,'play')).length,0)
})

test('Auto pause starts on deliberate control reveal, stays silent on quick close and never pauses a room',async t=>{
  const page=await launch(t)
  const {settings}=host(false,false)
  settings[0].settings.push({key:'pauseControls',label:'Player controls',index:1,values:['Off','On']},
    {key:'hide',label:'Hide controls after',index:0,values:['1 second']},
    {key:'pauseSpeed',label:'Speed',index:1,values:['Off','On']})
  const v=video()
  await patch(page,{video:v,settings})
  await page.locator('.player.hidden').waitFor()
  await page.keyboard.press('ArrowLeft')
  assert.equal((await sent(page,'mediaPlaying')).length,0)
  await page.mouse.move(218,210)
  await page.locator('.player.shown').waitFor()
  assert.deepEqual(await sent(page,'mediaPlaying'),[])
  await page.locator('.player.hidden').waitFor()
  await page.mouse.down()
  await page.mouse.up()
  await page.waitForFunction(()=>window.commands.some(v=>v.action==='mediaPlaying'&&!v.value))
  await patch(page,{video:{...v,state:'paused'}})
  assert.equal(await page.locator('.pause-title,.transport-flash').count(),0)
  await page.keyboard.press('Escape')
  await patch(page,{video:v})
  assert.deepEqual((await sent(page,'mediaPlaying')).map(v=>v.value),[false,true])
  assert.equal((await sent(page,'stop')).length,0)
  await page.keyboard.press('r')
  await page.keyboard.press('Escape')
  assert.deepEqual((await sent(page,'mediaPlaying')).map(v=>v.value),[false,true,false,true])
  await patch(page,{party:{role:'host',room:'SAMPLE'},video:v})
  await page.keyboard.press('r')
  await page.keyboard.press('Escape')
  assert.equal((await sent(page,'mediaPlaying')).length,4)
})


test('Stream consent is inline, starts on Cancel and supports remote approval without trapping Settings',async t=>{
  for(const [w,h,tv,phone,legacy] of [[960,540,true,false,true],[360,640,false,true,true],[1280,720,false,false,false]]){
    const data=host(tv,phone)
    data.settings.push({name:'Appearance',settings:[{key:'theme',label:'Theme',index:1,values:['Dark','Light','OLED Black','Monochrome']}]})
    const page=await launch(t,w,h,tv,phone,data,legacy)
    if(legacy)await withoutGrid(page)
    const button=name=>page.getByRole('button',{name,exact:true})
    await button('Stream').click()
    const input=page.getByLabel('Magnet link')
    const url='magnet:?xt=urn:btih:'+'a1'.repeat(20)
    await input.fill(url)
    const region=page.getByRole('region',{name:'Use this torrent without a proxy?'})
    const focused=async name=>page.waitForFunction(n=>document.activeElement?.textContent===n,name)
    await input.press('Enter')
    await focused('Cancel')
    assert.equal(await region.getAttribute('aria-modal'),null)
    assert.equal(await region.getAttribute('aria-describedby'),'permit-detail')
    await page.keyboard.press('ArrowRight')
    await focused('Allow once')
    assert.ok(await button('Allow once').evaluate(el=>parseFloat(getComputedStyle(el).outlineWidth)>0))
    await page.keyboard.press('ArrowLeft')
    await focused('Cancel')
    await shot(page,'consent-light-'+w,300)
    await page.keyboard.press('Enter')
    await input.waitFor()
    assert.deepEqual(await sent(page,'magnetOnce'),[])
    await input.press('Enter')
    await focused('Cancel')
    await page.keyboard.press('Tab')
    await focused('Allow once')
    await page.keyboard.press('Tab')
    assert.ok(await region.evaluate(el=>!el.contains(document.activeElement)))
    await button('Settings').click()
    await page.getByLabel('Search settings').waitFor()
    await button(phone?'Back':'Close Settings').click()
    await page.getByLabel('Search settings').waitFor({state:'hidden'})
    await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve()))))
    await button('Cancel').focus()
    await focused('Cancel')
    await page.keyboard.press('ArrowRight')
    await focused('Allow once')
    await page.keyboard.press('ArrowLeft')
    await focused('Cancel')
    await page.keyboard.press('ArrowRight')
    await focused('Allow once')
    await page.evaluate(()=>document.activeElement.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',repeat:true,bubbles:true,cancelable:true})))
    assert.deepEqual(await sent(page,'magnetOnce'),[])
    await page.keyboard.press('Enter')
    assert.deepEqual(await sent(page,'magnetOnce'),[{action:'magnetOnce',url}])
    await page.close()
  }
})

test('Stream keeps the pending proxy lock across tab switches and invalidates open consent',async t=>{
  const data=host(false,true)
  data.streamProxy={ready:false,only:false}
  const page=await launch(t,390,800,false,true,data)
  const tab=name=>page.locator('.bottom-bar').getByRole('button',{name,exact:true})
  await tab('Stream').click()
  const input=page.getByLabel('Magnet link')
  await input.fill('magnet:?xt=urn:btih:'+'17'.repeat(20))
  await input.press('Enter')
  await page.getByRole('region',{name:'Use this torrent without a proxy?'}).waitFor()
  await tab('Settings').click()
  await page.locator('.settings-group[aria-label=Stream]').click()
  await page.getByRole('switch',{name:'Proxy only'}).click()
  await tab('Stream').click()
  assert.ok(await page.getByRole('button',{name:'Allow once'}).isDisabled())
  assert.deepEqual(await sent(page,'magnetOnce'),[])
  await patch(page,{streamProxy:{ready:false,only:true}})
  await input.waitFor()
  assert.equal(await page.getByRole('region',{name:'Use this torrent without a proxy?'}).count(),0)
  await patch(page,{streamProxy:{ready:false,only:false}})
  await input.press('Enter')
  await page.getByRole('region',{name:'Use this torrent without a proxy?'}).waitFor()
  assert.deepEqual(await sent(page,'magnetOnce'),[])
})

test('Proxy only blocks direct opens, stale consent and retry without disabling protected links',async t=>{
  for(const [width,height,tv,phone] of [[1050,690,false,false],[360,740,false,true],[1024,576,true,false]]){
    const start=structuredClone(host(tv,phone))
    start.streamProxy={ready:false,only:false}
    const page=await launch(t,width,height,tv,phone,start)
    const button=name=>page.getByRole('button',{name,exact:true})
    await button('Stream').click()
    await button('Settings').click()
    await page.locator('.settings-group[aria-label=Stream]').click()
    const lock=page.getByRole('switch',{name:'Proxy only'})
    await lock.click()
    assert.deepEqual(await sent(page,'streamProxyOnly'),[{action:'streamProxyOnly',enabled:true}])
    await patch(page,{streamProxy:{ready:false,only:true}})
    await page.locator('.stream-lock[aria-checked=true]').waitFor()
    await shot(page,'stream-settings-'+width,390)
    await button(phone?'Back':'Close Settings').click()
    const input=page.getByLabel('Magnet link')
    const magnet='magnet:?xt=urn:btih:'+'71'.repeat(20)
    await input.fill(magnet)
    assert.equal(await button('Open link').isDisabled(),true)
    await input.press('Enter')
    assert.deepEqual(await sent(page,'magnetOnce'),[])
    await button('Open Settings').click()
    await page.locator('.stream-security').waitFor()
    await button(phone?'Back':'Close Settings').click()
    await patch(page,{streamProxy:{ready:true,only:true}})
    await input.fill(magnet+'&tr=https://tracker.example/a')
    await button('Open link').click()
    assert.equal((await sent(page,'streamLink')).length,1)
    await patch(page,{torrent:{error:'Proxy refused request.'}})
    assert.equal(await button('Try magnet without proxy').count(),0)
    const pick={token:122,files:[{id:1,title:'Tide',bytes:8e6}],peerOption:true}
    await patch(page,{torrent:{...pick,proxyCompatible:false}})
    assert.equal(await button('Play Tide').isDisabled(),true)
    await patch(page,{torrent:{...pick,proxyCompatible:true}})
    await button('Play Tide').click()
    assert.equal((await sent(page,'torrentPlay')).length,1)
    await patch(page,{torrent:{...pick,once:true}})
    await page.waitForFunction(()=>window.commands.some(c=>c.action==='torrentClear'))
    assert.deepEqual(await sent(page,'torrentPlayOnce'),[])
    assert.equal(await button('Allow once').count(),0)
    await page.close()
  }
})

test('A direct torrent always asks first, never unlocks video links or persists consent',async t=>{
  for(const [width,height,tv,phone] of [[1100,690,false,false],[360,760,false,true],[960,540,true,false]]){
    const page=await launch(t,width,height,tv,phone)
    const button=name=>page.getByRole('button',{name,exact:true})
    await patch(page,{streamProxy:{ready:false}})
    await button('Stream').click()
    const input=page.getByLabel('Magnet link')
    await input.fill('https://video.example/file.mp4')
    assert.ok(await button('Open link').isDisabled())
    await input.press('Enter')
    assert.deepEqual(await sent(page,'streamLink'),[])
    assert.equal(await button('Allow once').count(),0)
    await button('Settings').click()
    await page.getByLabel('Search settings').fill('proxy')
    await page.locator('.stream-security').click()
    const endpoint=page.getByLabel('Proxy address')
    await shot(page,'stream-proxy-'+width,420)
    await endpoint.fill('http://proxy.example')
    assert.ok(await button('Save proxy').isDisabled())
    await endpoint.fill('https://proxy.example:443')
    await page.getByLabel(/Password/).fill('example')
    assert.equal(await page.getByLabel(/Password/).getAttribute('type'),'password')
    await button('Save proxy').click()
    assert.equal(await page.getByLabel(/Password/).inputValue(),'')
    await patch(page,{streamProxy:{ready:true}})
    await page.locator('.stream-security').click()
    await button('Remove proxy').click()
    assert.deepEqual((await sent(page,'streamProxy')).at(-1),{action:'streamProxy',address:'',user:'',password:''})
    await patch(page,{streamProxy:{ready:false}})
    await page.locator('.stream-security').waitFor()
    await button(phone?'Back':'Close Settings').click()
    await input.waitFor()
    const magnet='magnet:?xt=urn:btih:'+'ba'.repeat(20)+'&tr=udp://tracker.example:1200'
    await input.fill(magnet)
    await input.press('Enter')
    await page.getByRole('region',{name:'Use this torrent without a proxy?'}).waitFor()
    assert.deepEqual(await sent(page,'magnetOnce'),[])
    assert.ok(await button('Cancel').evaluate(e=>e===document.activeElement))
    await button('Cancel').click()
    assert.deepEqual(await sent(page,'magnetOnce'),[])
    await button('Open link').click()
    await button('Allow once').click()
    assert.deepEqual(await sent(page,'magnetOnce'),[{action:'magnetOnce',url:magnet}])
    const file={peerOption:true,token:76,files:[{id:3,title:'Sea',bytes:59510123}]}
    await patch(page,{torrent:{...file,once:true}})
    await button('Play Sea').click()
    const approved={action:'torrentPlayOnce',token:76,id:3}
    assert.deepEqual(await sent(page,'torrentPlayOnce'),[approved])
    assert.deepEqual(await sent(page,'torrentPlay'),[])
    await patch(page,{torrent:{...file,token:79}})
    await button('Play Sea').click()
    await button('Cancel').click()
    assert.deepEqual(await sent(page,'torrentPlayOnce'),[approved])
    await button('Play Sea').click()
    await button('Allow once').click()
    assert.deepEqual(await sent(page,'torrentPlayOnce'),[approved,{action:'torrentPlayOnce',token:79,id:3}])
    await patch(page,{torrent:{...file,token:82,peerOption:false}})
    await button('Play Sea').click()
    assert.equal(await button('Allow once').count(),0)
    await page.locator('.stream-security').click()
    assert.ok(await button('Save proxy').isDisabled())
    await page.close()
  }
})

test('A failed proxy session can only be retried directly after a fresh explicit choice',async t=>{
  const page=await launch(t,1160,720,false,false)
  const button=name=>page.getByRole('button',{name,exact:true})
  await button('Stream').click()
  await patch(page,{torrent:{token:9,peerOption:true,files:[{id:2,title:'Harbour',bytes:32145555}]}})
  await button('Review direct access for Harbour').click()
  await page.getByRole('region',{name:'Use this torrent without a proxy?'}).waitFor()
  assert.deepEqual(await sent(page,'torrentPlayOnce'),[])
  await button('Cancel').click()
  await button('Play Harbour').click()
  assert.deepEqual(await sent(page,'torrentPlay'),[{action:'torrentPlay',token:9,id:2}])
  assert.deepEqual(await sent(page,'torrentPlayOnce'),[])
  await page.close()
})

test('Home waits for decoded artwork and the chosen title, ignores stale replies and keeps rail order',async t=>{
  const start=structuredClone(host(false,false))
  for(const x of start.settings[0].settings){
    if(x.key==='online')x.index=1
    if(x.key==='previews')x.index=0
  }
  const page=await launch(t,1366,768,false,false,start)
  const next=page.getByRole('button',{name:'Next title'})
  const title=()=>page.locator('.hero').getAttribute('aria-label')
  const order=()=>page.locator('.feed .rail [data-poster]').evaluateAll(list=>list.map(n=>n.dataset.poster))
  const original=await order()
  const detail=id=>({id:'tt100000'+id,description:'A story about '+id,episodes:[],year:'2024'})
  let release
  const waiting=new Promise(resolve=>{release=resolve})
  await page.route('**/matched/3/backdrop',async route=>{await waiting;await route.fallback()})
  await next.click()
  await page.waitForFunction(()=>window.commands.some(c=>c.action==='facts'&&c.id===2))
  await patch(page,{facts:{id:2,pending:true,detail:null}})
  assert.equal(await title(),'Last Tide')
  await next.click()
  await page.waitForFunction(()=>window.commands.some(c=>c.action==='facts'&&c.id===3))
  await patch(page,{facts:{id:2,detail:detail(2)}})
  assert.equal(await title(),'Last Tide')
  await patch(page,{facts:{id:3,detail:detail(3)}})
  await page.waitForTimeout(150)
  assert.equal(await title(),'Last Tide')
  release()
  await page.locator('.hero[aria-label="Night Train"] .matched-art.loaded[data-file$="/backdrop"]').waitFor()
  assert.equal(await page.locator('.hero .has-logo').count(),1)
  assert.deepEqual(await order(),original)
  await next.click()
  await page.locator('.hero .secondary').click()
  await patch(page,{facts:{id:4,detail:detail(4)}})
  await page.locator('.detail').waitFor()
  assert.equal(await title(),'Night Train')
})

test('Stream cards reopen the saved native image on Movies without connecting or showing an empty banner',async t=>{
  for(const [tv,phone] of [[false,false],[false,true],[true,false]]){
    const start=structuredClone(host(tv,phone))
    start.streamProxy.ready=false
    start.library={items:[{...items[3],stream:true,streamed:true}],rows:[{entries:[0],current:0}],shelves:[{title:'Continue Watching',rows:[0]}]}
    const page=await launch(t,phone?390:1280,phone?844:720,tv,phone,start)
    for(let visit=0;visit<2;visit++){
      if(visit)await page.reload()
      assert.equal(await page.locator('.hero').count(),0)
      await page.getByRole('button',{name:'Movies',exact:true}).first().click()
      const poster=page.locator('.grid [data-poster="4"]')
      await poster.locator('.saved-stream.loaded[data-file="./art/4/card"]').waitFor()
      assert.equal(await poster.locator('.stream-mark').innerText(),'Stream')
      assert.equal(await page.locator('.grid .matched-art').count(),0)
      assert.deepEqual(await page.evaluate(()=>window.commands.filter(c=>/^(preview|play|restart|torrent|reviewStream|magnetOnce|streamLink)/i.test(c.action))),[])
    }
    await page.close()
  }
})

test('Home promotes a matched stream only after details and a real poster, never its preview',async t=>{
  const start=structuredClone(host(false,false))
  start.settings[0].settings.find(x=>x.key==='online').index=1
  start.library={items:[{...items[3],stream:true,streamed:true}],rows:[{entries:[0],current:0}],shelves:[{title:'Stream',rows:[0]}]}
  const page=await launch(t,1280,720,false,false,start)
  const imdb='tt1234567'
  await patch(page,{posterMatch:{id:4,imdb,genres:'Adventure'}})
  await page.waitForFunction(()=>window.commands.some(c=>c.action==='facts'&&c.id===4))
  assert.equal(await page.locator('.hero').count(),0)
  await patch(page,{facts:{id:4,detail:{id:imdb,description:'A long journey.',genres:'Adventure',episodes:[]}}})
  await page.locator('.hero[aria-label="Detour"] .matched-art.loaded[data-file="./matched/4/poster"]').waitFor()
  assert.equal(await page.locator('.hero .stream-mark').innerText(),'Stream')
  await page.waitForTimeout(2600)
  assert.equal((await sent(page,'preview')).length,0)
  await patch(page,{facts:{id:4,offline:true}})
  await page.locator('.hero').waitFor({state:'detached'})
  assert.ok(await page.locator('[data-poster="4"] .stream-mark').count()>0)
})

test('A proxy-incompatible Resume offers only a new review of that saved stream',async t=>{
  const start=structuredClone(host(false,false))
  start.library.items[3].stream=true
  const page=await launch(t,1280,720,false,false,start)
  await patch(page,{streamReview:1})
  await patch(page,{streamReview:4})
  assert.deepEqual(await sent(page,'reviewStream'),[{action:'reviewStream',id:4}])
  await patch(page,{torrent:{token:99,peerOption:true,proxyCompatible:false,files:[{id:7,title:'Detour',bytes:1e7}]}})
  await page.getByRole('button',{name:'Play Detour',exact:true}).click()
  await page.getByRole('button',{name:'Allow once'}).waitFor()
  assert.equal((await sent(page,'torrentPlayOnce')).length,0)
  await page.getByRole('button',{name:'Cancel'}).click()
  await patch(page,{video:video()})
  await patch(page,{streamReview:4})
  assert.equal((await sent(page,'reviewStream')).length,1)
})

test('Stream history checks one saved selection again and never carries a direct permission into Resume',async t=>{
  const start=structuredClone(host(false,false))
  start.streamProxy.ready=false
  start.library.items[3].stream=true
  const page=await launch(t,1280,720,false,false,start)
  const button=name=>page.getByRole('button',{name,exact:true})
  await button('Stream').click()
  await button('Open Detour').click()
  assert.deepEqual(await sent(page,'reviewStream'),[])
  const review=token=>patch(page,{torrent:{token,savedId:4,peerOption:true,files:[{id:7,title:'Detour',bytes:1e7}]}})
  await button('Without proxy').click()
  assert.deepEqual(await sent(page,'reviewStream'),[{action:'reviewStream',id:4}])
  assert.deepEqual(await sent(page,'torrentPlayOnce'),[])
  await review(44)
  await page.waitForFunction(()=>window.commands.some(command=>command.action==='torrentPlayOnce'))
  assert.deepEqual(await sent(page,'torrentPlayOnce'),[{action:'torrentPlayOnce',token:44,id:7}])
  await patch(page,{torrent:null})
  await button('Open Detour').click()
  await button('Cancel').click()
  assert.equal((await sent(page,'reviewStream')).length,1)
  assert.equal((await sent(page,'torrentPlayOnce')).length,1)
  assert.equal((await sent(page,'play')).length,0)
})

test('Stream history route is explicit, fail-closed and fits the reference on Windows and phone',async t=>{
  for(const [w,h,phone] of [[1147,603,false],[1120,680,false],[860,518,false],[390,740,true]]){
    const start=structuredClone(host(false,phone))
    for(const index of [0,1,2,3])Object.assign(start.library.items[index],{stream:true,streamed:true,streamBytes:2240000000})
    const page=await launch(t,w,h,false,phone,start)
    const button=name=>page.getByRole('button',{name,exact:true})
    await page.emulateMedia({reducedMotion:'reduce'})
    const traffic=()=>page.evaluate(()=>window.commands.filter(c=>/^(?:reviewStream|torrentPlay|torrentPlayOnce|torrentClear|streamLink|magnetOnce|play|restart)$/.test(c.action)))
    await button('Stream').click()
    const history=page.getByRole('region',{name:'Stream history'})
    const card=history.locator('[data-stream-id="4"] .stream-entry')
    const modal=page.getByRole('dialog',{name:'Detour'})
    const review=(token,id=4,proxyCompatible=true,peerOption=true)=>patch(page,{torrent:{
      token,savedId:id,proxyCompatible,peerOption,files:[{id:7,title:'Detour',bytes:2240000000}]
    }})
    assert.equal(await card.locator('.stream-size').innerText(),'2.24 GB')
    assert.ok(await history.evaluate(node=>node.scrollWidth<=node.clientWidth+1))
    if(!phone){
      const cards=await history.locator('.stream-cover').evaluateAll(els=>els.map(el=>el.getBoundingClientRect().toJSON()))
      assert.equal(cards.length,4)
      for(const n of [1,2]){
        assert.equal(cards[n].y,cards[0].y)
        assert.ok(Math.abs(cards[n].width-cards[0].width)<.5)
        assert.ok(cards[n].x-cards[n-1].right>=5)
      }
      assert.ok(cards[3].y>cards[0].bottom)
      const buttons=await Promise.all([button('Open link').boundingBox(),button('Torrent file').boundingBox()])
      assert.ok(buttons.every(box=>box.height>=44))
      assert.equal(buttons[0].width,buttons[1].width)
      if(w===1147){
        approximate(cards[0].x,103);approximate(cards[0].width,309)
        approximate(cards[0].y,329);approximate(cards[0].height,151)
        approximate(buttons[0].y,197)
      }
    }
    await card.focus()
    await page.keyboard.press('Enter')
    await modal.waitFor()
    assert.deepEqual(await traffic(),[])
    assert.equal(await modal.getByText('2.24 GB').count(),0)
    const [left,right]=await Promise.all(['With proxy','Without proxy'].map(name=>modal.getByRole('button',{name}).boundingBox()))
    assert.ok(Math.abs(left.width-right.width)<.1&&left.height>=44&&right.height>=44&&right.x+right.width<=w)
    await shot(page,'stream-route-'+w)
    await page.keyboard.press('Escape')
    await modal.waitFor({state:'hidden'})
    await page.waitForFunction(()=>document.activeElement?.closest('[data-stream-id]')?.dataset.streamId==='4')
    assert.deepEqual(await traffic(),[])
    await card.click()
    await button('With proxy').click()
    assert.deepEqual(await traffic(),[{action:'reviewStream',id:4}])
    await patch(page,{torrent:{pending:true,savedId:4}})
    await button('Cancel').click()
    await review(80)
    assert.equal(await modal.count(),0)
    assert.deepEqual(await traffic(),[{action:'reviewStream',id:4}])
    await card.click()
    await button('With proxy').click()
    await review(81,1)
    await modal.getByRole('alert').waitFor()
    assert.equal((await sent(page,'torrentPlay')).length,0)
    assert.equal((await sent(page,'torrentPlayOnce')).length,0)
    await button('With proxy').click()
    await review(82,4,false)
    await modal.getByText('This stream cannot use the saved proxy.').waitFor()
    await button('Without proxy').click()
    await patch(page,{streamProxy:{ready:true,only:true}})
    await review(83)
    await modal.getByText('Proxy only is on. Direct connections are blocked.',{exact:true}).first().waitFor()
    assert.ok(await button('Without proxy').isDisabled())
    assert.equal((await sent(page,'torrentPlay')).length,0)
    assert.equal((await sent(page,'torrentPlayOnce')).length,0)
    assert.deepEqual(await sent(page,'streamProxyOnly'),[])
    await patch(page,{streamProxy:{ready:false,only:true}})
    const beforeSettings=await traffic()
    await button('With proxy').click()
    await page.getByRole('switch',{name:'Proxy only'}).waitFor()
    assert.deepEqual(await traffic(),beforeSettings)
    await page.close()
  }
})

test('Home separates played streams from Local and See all preserves the selected resume source',async t=>{
  for(const [tv,phone] of [[false,false],[false,true],[true,false]]){
    const start=structuredClone(host(tv,phone))
    for(const index of [0,3,6])Object.assign(start.library.items[index],{stream:true,streamed:index!==6})
    start.library.shelves.splice(1,0,{title:'Stream',rows:[3,0]})
    start.settings[0].settings.push({key:'genreRows',label:'Group by genre',values:['Off','On'],index:1})
    const page=await launch(t,phone?390:1280,phone?844:720,tv,phone,start)
    const rail=page.locator('[data-rail="Stream"]')
    const ids=scope=>scope.locator('[data-poster]').evaluateAll(cards=>cards.map(c=>c.dataset.poster))
    await rail.waitFor()
    assert.deepEqual(await ids(rail),['4','1'])
    assert.equal(await page.locator('[data-rail="Local"] .stream-mark').count(),0)
    assert.equal(await rail.locator('.stream-mark').count(),2)
    assert.equal(await rail.locator('.timeline').count(),0)
    assert.equal((await sent(page,'play')).length,0)
    start.settings[0].settings.at(-1).index=0
    await patch(page,{settings:start.settings})
    assert.deepEqual(await ids(rail),['4','1'])
    await rail.getByText('See all',{exact:true}).first().click()
    const entries=page.locator('.stream-history [data-stream-id]')
    await entries.first().waitFor()
    assert.deepEqual(await entries.evaluateAll(cards=>cards.map(c=>c.dataset.streamId)),['4','1'])
    await entries.first().locator('.stream-entry').click()
    assert.deepEqual(await sent(page,'reviewStream'),[])
    await page.getByRole('dialog',{name:'Detour'}).getByRole('button',{name:'With proxy'}).click()
    assert.deepEqual(await sent(page,'reviewStream'),[{action:'reviewStream',id:4}])
    assert.deepEqual(await sent(page,'play'),[])
    await page.close()
  }
})

test('Stream posters stay local and browsing never sends a preview, play or stream action',async t=>{
  const body=posterJpeg.toString('base64')
  for(const [tv,phone] of [[false,false],[false,true],[true,false]]){
    const start=structuredClone(host(tv,phone))
    start.streamProxy.ready=false
    for(const i of [0,3])Object.assign(start.library.items[i],{stream:true,streamed:true})
    start.library.shelves.push({title:'Stream',rows:[0,3]})
    const page=await launch(t,phone?390:1280,phone?844:720,tv,phone,start)
    const frame=id=>patch(page,{streamArt:{id,mime:'image/jpeg',body}})
    for(const id of [1,4,2])await frame(id)
    for(const id of [1,4]){
      const poster=page.locator('[data-poster="'+id+'"] .stream-still.loaded').first()
      await poster.waitFor({state:'attached'})
      assert.match(await poster.getAttribute('src'),/^blob:/)
    }
    assert.equal(await page.locator('[data-poster="2"] .stream-still').count(),0)
    await page.locator('.scroller [data-poster="4"] .poster-face').first().click()
    await page.locator('.detail-art .stream-still.loaded').first().waitFor()
    await page.waitForTimeout(2600)
    assert.deepEqual(await page.evaluate(()=>window.commands.filter(c=>/^(preview|play|restart|torrent|reviewStream|magnetOnce|streamLink)/i.test(c.action))),[])
    const low=start.settings[0].settings.find(s=>s.key==='low')
    low.index=1
    await patch(page,{settings:start.settings})
    await page.locator('.stream-still').first().waitFor({state:'detached'})
    await page.close()
  }
})

test('Cold start restores stream genre, poster and badge before new lookups and keeps them across Back',async t=>{
  for(const [tv,phone] of [[false,false],[false,true],[true,false]]){
    const start=structuredClone(host(tv,phone))
    const online=start.settings[0].settings.find(s=>s.key==='online')
    online.index=1
    start.settings[0].settings.push({key:'genreRows',label:'Group by genre',values:['Off','On'],index:1})
    const lib=start.library
    for(const i of [0,3])lib.items[i].stream=true
    lib.matches=[
      {id:1,imdb:'tt1000001',genres:'Adventure, Crime',poster:true},
      {id:4,imdb:'tt1000004',genres:'Adventure, Drama',poster:true},
      {id:2,imdb:'tt1000002',genres:'Mystery',poster:false},
      {id:3,imdb:'tt1000003',genres:'Wrong',poster:true},
      {id:2147483647,imdb:'tt1000005',genres:'Wrong',poster:true},
    ]
    lib.items[2].metadataId='tt1333333'
    const page=await launch(t,phone?390:1280,phone?844:720,tv,phone,start)
    const cards=page.locator('[data-rail="Adventure"] [data-poster]')
    const movie=cards.locator('img[data-file="./matched/4/poster"].loaded')
    const verify=async()=>{
      await cards.locator('..').first().scrollIntoViewIfNeeded()
      await movie.waitFor({state:'attached'})
      assert.equal(await cards.count(),2)
      assert.deepEqual(await cards.locator('.stream-mark').allTextContents(),['Stream','Stream'])
      assert.equal(await page.locator('[data-rail="Wrong"],[data-rail="Crime"],[data-rail="Drama"]').count(),0)
      assert.equal(await page.locator('[data-rail="Mystery"] [data-poster="2"]').count(),1)
      assert.equal(await page.locator('[data-rail="Local"] [data-poster="4"]').count(),0)
    }
    await verify()
    await page.reload()
    await verify()
    const old=await movie.evaluate(img=>{window.lastPoster=img;return img.src})
    await patch(page,{facts:{id:4,detail:{id:'tt1000004',genres:'Adventure, Drama',episodes:[]}}})
    await patch(page,{posterMatch:{id:4,imdb:'tt1000004',genres:'Drama, Adventure'}})
    await patch(page,{facts:null})
    await patch(page,{video:{...video(),id:4,torrent:true}})
    await page.locator('.player').waitFor()
    await patch(page,{video:null,library:lib})
    await page.locator('.player').waitFor({state:'detached'})
    await verify()
    assert.ok(await movie.evaluate((img,url)=>img===window.lastPoster&&img.src===url,old))
    assert.equal((await sent(page,'posterBatch')).some(c=>c.ids.includes(4)),false)
    await patch(page,{facts:{id:4,offline:true}})
    await verify()
    online.index=0
    await patch(page,{settings:start.settings})
    await page.locator('[data-rail="Adventure"]').waitFor({state:'detached'})
    assert.equal(await page.locator('img[data-file^="./matched/"]').count(),0)
    await page.close()
  }
})

test('An interrupted genre lookup recovers a visible saved poster without dropping its artwork',async t=>{
  const initial=structuredClone(host(false,false))
  initial.settings[0].settings.find(s=>s.key==='online').index=1
  initial.settings[0].settings.push({key:'genreRows',label:'Group by genre',values:['Off','On'],index:1})
  initial.library.matches=[
    {id:2,imdb:'tt1000002',genres:'',poster:true},
    {id:3,imdb:'tt1000003',genres:'Comedy',poster:true},
  ]
  initial.library.items[1].metadataId='tt1000002'
  const page=await launch(t,1366,768,false,false,initial)
  const cover='[data-poster="2"] img[data-file="./matched/2/poster"].loaded'
  await page.locator('[data-rail="Local"] [data-poster="2"]').scrollIntoViewIfNeeded()
  await page.locator('[data-rail="Local"] '+cover).waitFor({state:'attached'})
  await page.waitForFunction(()=>window.commands.some(c=>c.action==='posterBatch'&&c.ids.includes(2)))
  assert.equal((await sent(page,'posterBatch')).some(c=>c.ids.includes(3)),false)
  await patch(page,{posterMatch:{id:2,imdb:'tt1000002',genres:'Mystery, Drama'}})
  await page.locator('[data-rail="Mystery"] '+cover).waitFor({state:'attached'})
  await patch(page,{library:initial.library})
  assert.equal(await page.locator('[data-rail="Mystery"] '+cover).count(),1)
  assert.equal(await page.locator('[data-rail="Local"] [data-poster="2"]').count(),0)
})

test('Watch Party asks how to host and offline group chat remains separate from playback',async t=>{
  const page=await launch(t)
  await patch(page,{party:{role:'off'},server:{role:'off'}})
  const btn=name=>page.getByRole('button',{name,exact:true}).first()
  await page.locator('.browse-page [aria-label=Share]').click()
  await btn('Watch Party').click()
  const start=btn('Host this video')
  await start.waitFor()
  assert.ok(await start.isDisabled())
  await btn('Group chat').click()
  await start.click()
  assert.deepEqual(await sent(page,'host'),[{action:'host',id:1,chat:true}])
  const party={role:'host',room:'ABC321',chat:true,title:'Last Tide',members:1,
    messages:[{id:1,device:2,kind:'text',text:'<b>வணக்கம்</b>'},{id:2,device:2,kind:'gif',text:'cheer'}]}
  await patch(page,{party,video:video()})
  await page.locator('.group-chat').waitFor()
  assert.equal(await page.locator('.chat-line b').count(),0)
  assert.ok((await page.getByRole('log').textContent()).includes('<b>வணக்கம்</b>'))
  await page.waitForFunction(()=>document.querySelector('.chat-line img')?.naturalWidth===48)
  const input=page.getByRole('textbox',{name:'Message the room'})
  await input.fill('Hello there')
  await input.press('Enter')
  await page.waitForFunction(()=>document.querySelector('.reactions button')?.getAttribute('aria-disabled')==='false')
  await btn('Send 🔥').click()
  await btn('GIF').click()
  await page.waitForFunction(()=>document.querySelector('.reactions button')?.getAttribute('aria-disabled')==='false')
  await btn('Send love GIF').click()
  assert.deepEqual((await sent(page,'partyMessage')).map(m=>m.content),
    [{kind:'text',text:'Hello there'},{kind:'emoji',text:'🔥'},{kind:'gif',text:'love'}])
  assert.deepEqual(await sent(page,'partyControl'),[])
  assert.deepEqual(await sent(page,'mediaPlaying'),[])
  await shot(page,'offline-group-chat')
})

test('Synced receiver audio protects sender volume until the user disconnects or switches movies',async t=>{
  for(const [w,h,tv,phone] of screenSizes){
    const page=await launch(t,w,h,tv,phone,sharingHost(tv,phone))
    const server={role:'host',room:'ABC321',castSourceId:1,following:5,senderMuted:true,members:1,devices:[5],syncDevices:[5],
      items:[{id:1,castAt:325000,title:'Last Tide',bytes:1000,folder:'Cast',audioOnly:false}]}
    await patch(page,{server,video:{...video(),state:'paused',volume:64}})
    await page.locator('.volume-toggle').click()
    await page.getByText('Audio on Device 5',{exact:true}).waitFor()
    assert.equal(await page.locator('#player-volume-rail input').count(),0)
    await page.keyboard.press('ArrowUp')
    await page.keyboard.press('Control+ArrowUp')
    await page.mouse.wheel(0,130)
    await shot(page,'cast-audio-receiver-'+(tv?'tv':phone?'phone':'desktop'),300)
    for(const cmd of ['volume','mute'])assert.deepEqual(await sent(page,cmd),[])
    await patch(page,{server:{...server,castSourceId:2}})
    const volume=page.locator('#player-volume-rail input')
    assert.equal(await volume.inputValue(),'64')
    await patch(page,{server})
    await page.getByText('Audio on Device 5',{exact:true}).waitFor()
    await patch(page,{server:{role:'off'}})
    assert.equal(await volume.inputValue(),'64')
    await page.close()
  }
})

test('Cast Sync follows only the selected screen and can return to independent playback',async t=>{
  const page=await launch(t)
  const server={role:'host',room:'ABC321',castSourceId:1,members:2,devices:[3,5],syncDevices:[5],
    items:[{id:1,castAt:325000,title:'Last Tide',bytes:1000,folder:'Cast',audioOnly:false}]}
  const btn=name=>page.getByRole('button',{name,exact:true}).first()
  await patch(page,{party:{role:'off'},server,video:{...video(),state:'paused'}})
  await btn('Casting').click()
  assert.equal(await btn('Sync with Device 3').count(),0)
  await btn('Sync with Device 5').click()
  assert.deepEqual(await sent(page,'serverSync'),[{action:'serverSync',device:5,room:'ABC321'}])
  await patch(page,{server:{...server,following:5}})
  await btn('Casting').click()
  await shot(page,'cast-sync')
  await btn('Watch independently').click()
  assert.deepEqual((await sent(page,'serverSync')).at(-1),{action:'serverSync',device:0,room:'ABC321'})
  assert.deepEqual(await sent(page,'mediaPlaying'),[{action:'mediaPlaying',id:1,value:true}])
  for(const name of ['serverLeave','serverKick','serverCast','seek','pause'])assert.deepEqual(await sent(page,name),[])
})

test('Receive Cast follows the paired sender media and Device Cast requires a separate tap',async t=>{
  for(const audioOnly of [false,true]){
    const page=await launch(t,1440,900,false,false,sharingHost(false,false))
    await patch(page,{party:{role:'off'},server:{role:'off'}})
    const btn=name=>page.getByRole('button',{name,exact:true}).first()
    await page.locator('.navbar [aria-label="Cast"]').click()
    assert.deepEqual(await sent(page,'screenCast'),[])
    await btn('Device Cast').click()
    assert.deepEqual(await sent(page,'screenCast'),[{action:'screenCast'}])
    assert.deepEqual(await sent(page,'serverScan'),[])
    await btn('Receive Cast').click()
    const dialog=page.getByRole('dialog',{name:'Receive Cast'})
    await dialog.getByRole('heading',{name:'Nearby servers',exact:true}).waitFor()
    assert.equal(await dialog.getByRole('group',{name:'Receive Cast as'}).count(),0)
    await btn('Refresh').click()
    assert.equal((await sent(page,'serverScan')).length,2)
    const room=audioOnly?'DEF456':'ABC123'
    const other=audioOnly?'ABC123':'DEF456'
    const modes={ABC123:'video',DEF456:'audio'}
    await patch(page,{server:{role:'off',rooms:[room,other,'FEDCBA'],roomModes:modes}})
    const videoRow=dialog.getByRole('button',{name:/Open Player.*ABC123/})
    const audioRow=dialog.getByRole('button',{name:/Open Player.*DEF456/})
    assert.equal(await videoRow.getByRole('img',{name:'Video and audio'}).locator('svg').count(),2)
    assert.equal(await audioRow.getByRole('img',{name:'Audio only'}).locator('svg').count(),1)
    assert.equal(await dialog.getByRole('button',{name:/Open Player.*FEDCBA/}).getByRole('img').count(),0)
    await dialog.getByRole('button',{name:new RegExp('Open Player.*'+room)}).click()
    const field=dialog.getByRole('textbox',{name:'Server code'})
    await field.fill('0123')
    assert.ok(await btn('Connect').isDisabled())
    await shot(page, 'receive-cast-automatic-'+(audioOnly?'audio':'video'),300)
    await field.fill('0123 4567')
    await btn('Connect').click()
    assert.deepEqual(await sent(page,'serverJoin'),[{action:'serverJoin',room,code:'01234567'}])
    assert.deepEqual(await sent(page,'serverPlay'),[])
    await patch(page,{server:{role:'guest',room,items:[{id:1,castAt:2000,title:'Last Tide',folder:'Cast',bytes:1000,audioOnly}]}})
    await dialog.waitFor({state:'hidden'})
    assert.deepEqual(await sent(page,'serverPlay'),[{action:'serverPlay',id:1}])
    await page.close()
  }
})

const screenSizes=[[1280,720,false,false],[390,844,false,true],[1280,720,true,false]]
test('Old WebViews scroll only Settings content and keep the header, search and phone navigation visible',async t=>{
  if(!existsSync(join(build,'compat','app.js')))return t.skip('Build with --android first')
  for(const phone of [true,false]){
    const data=host(!phone,phone)
    data.device.clearLibrary=true
    const page=await launch(t,phone?360:960,phone?640:540,!phone,phone,data,true)
    // Current Chromium supports inset and sticky even when running the
    // compatibility bundle. Remove both just as Chromium 52 does.
    await page.addInitScript(()=>{
      const supports=CSS.supports.bind(CSS)
      CSS.supports=(...args)=>args[0]==='position'&&args[1]==='sticky'?false:supports(...args)
    })
    const css=(await readFile(join(build,'compat','app.css'),'utf8'))
      .replace(/([;{]\s*)inset\s*:[^;}]+/g,'$1')
      .replace(/@supports not \(position:sticky\)/g,'@media all')
      .replace(/position:sticky/g,'position:static')
    await page.route(originUrl+'app.css',r=>r.fulfill({contentType:'text/css',body:css}))
    await page.reload()
    const bar=phone?'.bottom-bar':'.navbar'
    await page.locator(bar+' [aria-label=Settings]').click()
    const panel=page.locator(phone?'.phone-settings':'[role=dialog][aria-label=Settings]')
    const list=panel.locator('.panel-content')
    const search=panel.getByLabel('Search settings')
    await search.waitFor()
    await panel.evaluate(el=>Promise.all(el.getAnimations({subtree:true})
      .filter(a=>a.effect.getTiming().iterations!==Infinity).map(a=>a.finished.catch(()=>{}))))
    for(const [width,height] of phone?[[360,640],[640,360]]:[[960,540]]){
      await page.setViewportSize({width,height})
      await list.evaluate(el=>{el.scrollTop=el.scrollHeight})
      await page.waitForFunction(()=>{
        const list=document.querySelector('.panel-content')
        return list.scrollTop>20&&list.querySelector('.setting-search').style.transform==='translateY('+list.scrollTop+'px)'
      })
      const frame=await panel.evaluate((panel,bar)=>{
        const rect=selector=>document.querySelector(selector).getBoundingClientRect()
        const header=rect('.panel-header'),search=rect('.setting-search'),nav=rect(bar)
        return [Math.round(header.top),Math.round(search.top-header.bottom),
          Math.round(panel.getBoundingClientRect().bottom),Math.round(nav.top),Math.round(nav.bottom),
          document.querySelector('.app').scrollTop,Math.round(rect('.about').bottom)]
      },bar)
      const [top,gap,bottom,navTop,navBottom,background,footer]=frame
      assert.ok(top>=0&&Math.abs(gap)<=1&&footer<=bottom+1&&footer>0,JSON.stringify(frame))
      assert.equal(background,0)
      if(phone){
        assert.equal(top,0)
        assert.equal(navBottom,height)
        assert.equal(bottom,navTop)
      }else assert.equal(bottom,height-14)
      await search.fill('clear library')
      await panel.getByText('Clear library',{exact:true}).waitFor()
      assert.equal(await list.evaluate(el=>el.scrollTop),0)
      await search.fill('')
    }
    await page.close()
  }
})

test('Settings fills the right column below the gear without jumping on search, scroll or return',async t=>{
  const layouts=[[960,540,true,false],[1366,768,false,false],[640,360,false,false],[1920,1080,true,false]]
  if(existsSync(join(build,'compat','app.js')))layouts.push([960,540,true,true])
  for(const [width,height,tv,compat] of layouts){
    const initial=host(tv,false)
    initial.library={items:[],rows:[],shelves:[]}
    Object.assign(initial.device,{clearLibrary:true,clearArtwork:true})
    const page=await launch(t,width,height,tv,false,initial,compat)
    const gear=page.locator('.navbar [aria-label="Settings"]')
    const menu=page.getByRole('dialog',{name:'Settings',exact:true})
    const search=page.getByLabel('Search settings')
    const measure=()=>menu.evaluate(el=>{
      const button=document.querySelector('.navbar [aria-label="Settings"]').getBoundingClientRect()
      return {left:el.offsetLeft,top:el.offsetTop,w:el.offsetWidth,h:el.offsetHeight,
        gear:Math.round(button.bottom),overflow:el.scrollWidth-el.clientWidth}
    })
    if(tv){await gear.focus();await page.keyboard.press('Enter')}
    else await gear.click()
    await search.waitFor()
    const before=await measure()
    assert.ok(Math.abs(before.top-before.gear)<=1,JSON.stringify(before))
    assert.equal(before.w,Math.round(Math.max(320,Math.min(width*.375,640))))
    assert.equal(before.overflow,0)
    const gap=height<400?8:14
    assert.ok(Math.abs(width-before.left-before.w-gap)<=1)
    assert.ok(Math.abs(height-before.top-before.h-gap)<=1)
    await menu.locator('.panel-content').evaluate(el=>{el.scrollTop=el.scrollHeight})
    await shot(page,'settings-below-gear-'+width+(compat?'-legacy':''))
    assert.deepEqual(await measure(),before)
    await search.fill('clear library')
    await menu.getByText('Clear library',{exact:true}).waitFor()
    assert.deepEqual(await measure(),before)
    await menu.getByText('Clear library',{exact:true}).click()
    await page.getByRole('button',{name:'Cancel',exact:true}).click()
    await search.waitFor()
    assert.deepEqual(await measure(),before)
    assert.deepEqual(await sent(page,'clearLibrary'),[])
    if(width===1366){
      for(const w of [390,320]){
        await page.setViewportSize({width:w,height:844})
        await page.waitForFunction(()=>{
          const opener=Array.from(document.querySelectorAll('button[aria-label="Settings"]')).find(el=>el.offsetWidth)
          return opener&&document.querySelector('.panel')?.dataset.anchored===(opener.closest('.navbar')?'top':'bottom')
        })
        const portrait=await menu.boundingBox()
        assert.ok(portrait.x>=0&&portrait.x+portrait.width<=w&&portrait.y>=0&&portrait.y+portrait.height<=844,JSON.stringify(portrait))
      }
      await page.setViewportSize({width,height})
      await page.waitForFunction(()=>document.querySelector('.panel')?.dataset.anchored==='settings')
      assert.deepEqual(await measure(),before)
    }
    await page.close()
  }
})

test('Settings and player motion share timings across desktop, phone, TV and legacy Android',async t=>{
  const variants=screenSizes.map(size=>[...size,false])
  if(existsSync(join(build,'compat','app.js')))for(const size of screenSizes.slice(1))variants.push([...size,true])
  for(const [w,h,tv,phone,compat] of variants){
    const initial=host(tv,phone)
    initial.device.compactMotion=tv||phone
    const speed={key:'motionSpeed',index:1,label:'Animation speed',values:['Slow','Normal','Fast']}
    const motion={key:'motion',index:0,label:'Motion',values:['Full','Reduced','Off']}
    initial.settings.push({name:'Appearance',settings:[speed,motion]})
    const page=await launch(t,w,h,tv,phone,initial,compat)
    await page.locator((phone?'.bottom-bar':'.navbar')+' [aria-label=Settings]').click()
    const measure=selector=>page.locator(selector).first().evaluate(el=>{
      const css=getComputedStyle(el)
      return [css.animationName,parseFloat(css.animationDuration)*1000,parseFloat(css.transitionDuration)*1000]
    })
    const apply=async(index,mode=0,systemMotionOff=false)=>{
      speed.index=index
      motion.index=mode
      await patch(page,{settings:initial.settings,systemMotionOff})
      await page.waitForFunction(([s,m])=>document.documentElement.dataset.motionSpeed===s&&
        document.documentElement.dataset.motion===m,[speed.values[index],systemMotionOff?'Off':motion.values[mode]])
    }
    for(const [index,factor] of [[1,1],[0,1.38],[2,.73]]){
      await apply(index)
      const [name,ms]=await measure('.panel')
      assert.equal(name,phone?'content-in':'panel-in')
      approximate(ms,340*factor)
      approximate((await measure('.settings-options'))[1],260*factor)
    }
    await apply(1,1)
    assert.equal((await measure('.panel'))[0],'none')
    await apply(1,2)
    assert.deepEqual(await measure('.panel'),['none',0,0])
    await page.keyboard.press('Escape')
    await patch(page,{video:video()})
    await page.locator('.player .transport').waitFor({state:'attached'})
    for(const [index,factor] of [[1,1],[0,1.38],[2,.73]]){
      await apply(index)
      approximate((await measure('.player .transport'))[2],340*factor)
      approximate((await measure('.player .transport header'))[2],410*factor)
    }
    await apply(1,0,true)
    assert.equal((await measure('.player .transport'))[2],0)
    assert.deepEqual(await sent(page,'rate'),[])
    await page.close()
  }
})
function sharingHost(tv,phone){
  const data=host(tv,phone)
  data.server={role:'off'}
  data.party={role:'off'}
  data.settings.push({name:'Audio',settings:[
    {key:'audioVisual',label:'Audio visual',index:0,values:['Bloom','Silk','Orbit','Still']},
    {key:tv?'tvSound':phone?'channels':'output',label:'Audio output',index:0,values:['Auto','Stereo']},
    {key:'restore',label:'Audio enhancement',index:0,values:['Off','Dialogue','Studio surround']},
    {key:'eq',label:'Equalizer',index:0,values:['Off','Flat','Acoustic']},
    {key:'gain',label:'ReplayGain',index:0,values:['Off','Track','Album']},
  ]})
  return data
}
test('Only the Share button offers Local Share and Watch Party, even when Add is opened first',async t=>{
  for(const [w,h,tv,phone] of screenSizes){
    const page=await launch(t,w,h,tv,phone,sharingHost(tv,phone))
    const nav=page.locator('.navbar')
    const modal=page.getByRole('dialog')
    const noSharing=async()=>{
      await modal.waitFor()
      await checkOverlaySize(modal,'Library menu')
      assert.doesNotMatch(await modal.innerText(),/Local Share|Local Server|Watch Party/i)
      await page.keyboard.press('Escape')
      await modal.waitFor({state:'hidden'})
    }
    await nav.locator('[aria-label="Add video"],[aria-label="Add local video"]').click()
    await noSharing()
    if(phone){
      await page.locator('.bottom-bar [aria-label=Settings]').click()
      assert.doesNotMatch(await page.getByRole('region',{name:'Settings'}).innerText(),/Local Share|Local Server|Watch Party/i)
      await page.keyboard.press('Escape')
    }else{
      await nav.getByRole('button',{name:'Settings',exact:true}).click()
      await noSharing()
    }
    await page.locator('[data-rail="Continue Watching"] [data-poster="4"] .poster-face').click()
    await openTitleOptions(page)
    await noSharing()
    await page.locator('.detail').getByRole('button',{name:'Share',exact:true}).click()
    await modal.getByRole('button',{name:'Watch Party',exact:true}).waitFor()
    await checkOverlaySize(modal,'Share')
    await page.keyboard.press('Escape')
    await page.locator('[aria-label="Close details"]').click()
    await page.locator('.browse-page').getByRole('button',{name:'Share',exact:true}).click()
    await modal.getByRole('button',{name:'Local Share',exact:true}).waitFor()
    await modal.getByRole('button',{name:'Watch Party',exact:true}).waitFor()
    for(const action of ['serverScan','serverStart','serverJoin','discover','host','serverCast'])
      assert.deepEqual(await sent(page,action),[])
  }
})
test('Full bleed phone keeps Share on Home and the Browse menu free of local sharing options',async t=>{
  const data=sharingHost(false,true)
  data.settings[0].settings.find(s=>s.key==='home').index=1
  data.library.items=items.map((v,i)=>({...v,stream:i===6||i===7,audioOnly:i===8||i===9}))
  data.library.shelves=[...shelves,{title:'Stream',rows:[6,7]},{title:'Audio',rows:[8,9]}]
  const page=await launch(t,360,780,false,true,data)
  const nav=page.locator('.navbar')
  await nav.locator('[aria-label=Browse]').click()
  const browse=page.getByRole('dialog',{name:'Browse'})
  await browse.waitFor()
  assert.doesNotMatch(await browse.innerText(),/Watch Party|Local Server|Local Share/)
  await browse.getByText('Add to library',{exact:true}).click()
  const add=page.getByRole('dialog',{name:'Add to library'})
  await add.waitFor()
  assert.doesNotMatch(await add.innerText(),/Watch Party|Local Server|Local Share|Cast/)
  await page.keyboard.press('Escape')
  const feed=page.locator('.feed')
  const share=nav.locator('[aria-label=Share]')
  await share.waitFor()
  await feed.evaluate(el=>{el.scrollTop=el.scrollHeight})
  assert.equal(await page.locator('.hero [aria-label=Share]').count(),0)
  await share.waitFor()
  await feed.evaluate(el=>{el.scrollTop=0})
  await share.click()
  await page.getByRole('button',{name:'Local Share',exact:true}).waitFor()
  await page.getByRole('button',{name:'Watch Party',exact:true}).waitFor()
})
test('The Cast button manages an active cast without opening the Local Share catalogue',async t=>{
  const data=sharingHost(false,false)
  data.server={role:'host',room:'ABC321',castSourceId:1,members:1,devices:[1],
    items:[{id:1,castAt:1000,title:'Last Tide',bytes:1000,folder:'Cast',audioOnly:false}]}
  const page=await launch(t,1280,720,false,false,data)
  await page.locator('.navbar [aria-label=Cast]').click()
  await page.locator('.cast-controls').waitFor()
  assert.equal(await page.getByRole('dialog',{name:'Local Server'}).count(),0)
  await patch(page,{server:{role:'off'}})
  await page.getByRole('dialog').waitFor({state:'hidden'})
  assert.deepEqual(await sent(page,'serverScan'),[])
})
test('Share opens independent and group options, Details casts the selected title next to More',async t=>{
  for(const [w,h,tv,phone] of screenSizes){
    const group=tv?'tv':phone?'phone':'desktop'
    const page=await launch(t,w,h,tv,phone,sharingHost(tv,phone))
    const nav=page.locator('.navbar')
    const share=page.locator('.browse-page').getByRole('button',{name:'Share',exact:true})
    assert.equal(await nav.locator('[aria-label*="History" i],[aria-label="Continue Watching"]').count(),0)
    await share.waitFor({state:'visible'})
    assert.equal(await share.locator('svg path').count(),1)
    await shot(page,'share-button-'+group,360)
    await share.click()
    const dialog=page.getByRole('dialog',{name:'Share',exact:true})
    assert.equal(await dialog.locator('.share-context').count(),0)
    await dialog.getByText('Local Share',{exact:true}).waitFor()
    await dialog.getByText('Find a server',{exact:true}).waitFor()
    await dialog.getByText('Watch Party',{exact:true}).waitFor()
    await shot(page,'share-menu-'+group,360)
    await dialog.getByText('Local Share',{exact:true}).click()
    assert.equal(await page.getByRole('button',{name:'Find a server',exact:true}).count(),0)
    await page.getByRole('dialog',{name:'Local Server'}).waitFor()
    await page.keyboard.press('Escape')
    await share.click()
    await dialog.getByText('Watch Party',{exact:true}).click()
    await page.getByRole('dialog',{name:'Watch Party'}).waitFor()
    await page.keyboard.press('Escape')
    await page.locator('[data-rail="Continue Watching"] [data-poster="4"] .poster-face').click()
    const cast=page.locator('.detail-head [aria-label="Cast"]')
    await cast.waitFor()
    assert.equal(await page.locator('.detail [aria-label="Share"] svg path').count(),1)
    // Both controls travel with the same opening sheet. Sample their
    // centres in one layout pass, including during the first moving frame.
    const [a,b]=await page.locator('.detail-head').evaluate(header=>
      ['Cast',header.querySelector('[aria-label="More options"]')?'More options':'Settings'].map(name=>header.querySelector('[aria-label="'+name+'"]').getBoundingClientRect().toJSON()))
    assert.ok(a.x+a.width<=b.x+1)
    if(!phone&&w>=700){
      // The approved movie layout spaces Cast and Settings to 7.9% of the viewport.
      // This initial animation sample preserves order without requiring a compact gap.
      assert.ok(b.x-a.x<=w*.079+2)
    }else assert.ok(b.x-a.x<2*a.width)
    approximate(a.y+a.height/2,b.y+b.height/2)
    await shot(page,'details-cast-'+group,450)
    await page.locator('.detail [aria-label="Share"]').click()
    await dialog.getByText('Share movie',{exact:true}).waitFor()
    await dialog.getByText('Detour',{exact:true}).waitFor()
    const preview=dialog.locator('.share-context-art')
    await preview.waitFor()
    await dialog.locator('.share-context').focus()
    await checkSharePreview(dialog)
    await shot(page,'share-title-'+group,380)
    const frame=el=>({x:el.offsetLeft,y:el.offsetTop,b:el.offsetTop+el.offsetHeight,w:el.offsetWidth})
    const base=await dialog.evaluate(frame)
    async function sameFrame(menu){
      const box=await menu.evaluate(frame)
      const report=JSON.stringify({group,base,box})
      for(const key of ['x','w',phone?'b':'y'])assert.ok(Math.abs(box[key]-base[key])<=1,report)
    }
    assert.equal(await dialog.getByRole('button',{name:'Local Share'}).count(),0)
    await dialog.getByRole('button',{name:'Watch Party'}).click()
    await page.locator('.room-options').waitFor()
    await shot(page,'share-party-'+group,420)
    await sameFrame(page.getByRole('dialog',{name:'Watch Party'}))
    assert.equal(await page.getByRole('button',{name:/Find a server/}).count(),0)
    await page.keyboard.press('Escape')
    await page.locator('.detail [aria-label="Share"]').click()
    await dialog.getByText('Share movie',{exact:true}).click()
    await page.getByRole('dialog',{name:'Local Server'}).waitFor()
    await sameFrame(page.getByRole('dialog',{name:'Local Server'}))
    assert.deepEqual(await sent(page,'serverShareTitle'),[{action:'serverShareTitle',id:4}])
    assert.deepEqual(await sent(page,'serverStart'),[])
    assert.equal(await page.locator('.single-review').count(),1)
    await patch(page,{server:{role:'off',connecting:true}})
    assert.equal(await page.locator('.server-entry').count(),0)
    await patch(page,{server:{role:'off',message:'Could not read the selected file'}})
    await page.getByRole('button',{name:'Try again'}).click()
    assert.equal((await sent(page,'serverShareTitle')).length,2)
    assert.deepEqual(await sent(page,'serverPickFile'),[])
    assert.deepEqual(await sent(page,'serverPick'),[])
    await patch(page,{server:{role:'off',folders:[{id:1,count:1,name:'Selected file'}],
      items:[{...serverItems[0],id:1,reviewId:33,title:'Detour'}]}})
    const confirm=page.getByRole('button',{name:'Start sharing',exact:true})
    await confirm.waitFor()
    await page.locator('.single-review .share-preview .art.loaded').first().waitFor()
    await shot(page,'share-one-'+group,440)
    await confirm.click()
    assert.deepEqual(await sent(page,'serverStart'),[{action:'serverStart',reviewId:33}])
    await patch(page,{server:{role:'off'}})
    await page.keyboard.press('Escape')
    await cast.click()
    await shot(page,'cast-method-'+group,300)
    await page.getByRole('button',{name:'Device Cast',exact:true}).click()
    assert.deepEqual(await sent(page,'screenCast'),[{action:'screenCast'}])
    assert.equal(await page.getByRole('group',{name:'Cast mode'}).count(),0)
    assert.deepEqual(await sent(page,'serverCastTitle'),[])
    await page.getByRole('button',{name:'Start casting',exact:true}).click()
    const listen=page.getByRole('button',{name:'Audio only',exact:true})
    const audioSupported=!tv&&!phone
    assert.equal(await listen.isEnabled(),audioSupported)
    if(audioSupported)await listen.focus()
    await shot(page,'send-audio-'+group,380)
    await page.getByRole('button',{name:audioSupported?'Audio only':'Video & Audio',exact:true}).click()
    assert.deepEqual(await sent(page,'serverCastTitle'),[{action:'serverCastTitle',id:4,...(audioSupported?{audioOnly:true}:{})}])
    assert.equal((await sent(page,'serverCast')).length,0)
    assert.equal((await sent(page,'play')).length,0)
    await patch(page,{server:{role:'host',castSourceId:4,items:[{id:1,title:'Detour',folder:'Cast',bytes:2000,audioOnly:true}]}})
    assert.equal(await nav.locator('[data-sharing]').count(),0)
    assert.equal(await nav.locator('[aria-label^="Add "]').evaluate(b=>getComputedStyle(b,'::after').content),'none')
    await page.close()
  }
})

test('Android movie recovery reviews only the replacement file and reports start errors without switching to folders',async t=>{
  const page=await launch(t,360,720,false,true,sharingHost(false,true))
  await page.locator('[data-rail="Continue Watching"] [data-poster="4"] .poster-face').click()
  await page.locator('.detail [aria-label="Share"]').click()
  await page.getByText('Share movie',{exact:true}).click()
  const review=page.locator('.single-review')
  const choose=review.getByRole('button',{name:'Choose file'})
  await patch(page,{server:{role:'off',message:'File access expired. Choose the file again.'}})
  await choose.click()
  await patch(page,{server:{role:'off',connecting:true}})
  assert.equal(await review.locator('button').count(),1)
  await patch(page,{server:{role:'off',message:'No file selected.'}})
  await choose.click()
  assert.equal((await sent(page,'serverPickFile')).length,2)
  const selected={role:'off',folders:[{id:3,count:1,name:'Selected file'}],
    items:[{...serverItems[0],id:1,reviewId:42,title:'New film',audioOnly:false}]}
  await patch(page,{server:selected})
  await review.getByText('New film',{exact:true}).waitFor()
  await review.locator('.review-frame img[data-loaded]').waitFor()
  assert.equal(await review.locator('.art').count(),0)
  assert.deepEqual(await sent(page,'serverPick'),[])
  assert.deepEqual(await sent(page,'serverStart'),[])
  const start=review.getByRole('button',{name:'Start sharing'})
  await start.click()
  await patch(page,{server:{...selected,message:'Could not start sharing. Check your Wi-Fi and try again.'}})
  await review.getByText(/Could not start sharing/).waitFor()
  await start.click()
  assert.deepEqual(await sent(page,'serverStart'),Array(2).fill({action:'serverStart',reviewId:42}))
  for(const action of ['serverPick','serverScan','folder'])assert.deepEqual(await sent(page,action),[])
  await patch(page,{server:{role:'off'}})
  await review.getByText('Selection interrupted. Check the file again.').waitFor({timeout:6000})
  await review.getByRole('button',{name:'Try again'}).click()
  assert.deepEqual((await sent(page,'serverShareTitle')).at(-1),{action:'serverShareTitle',id:4})
  await page.close()
})

test('Clear library is visible in Settings and sends an app-only action',async t=>{
  for(const [w,h,tv,phone] of screenSizes){
    const data=host(tv,phone)
    data.device.clearLibrary=true
    const page=await launch(t,w,h,tv,phone,data)
    await page.locator((phone?'.bottom-bar':'.navbar')+' [aria-label=Settings]').click()
    const search=page.getByRole('searchbox',{name:'Search settings'})
    await search.fill('clear library')
    const clear=page.getByRole('button',{name:'Clear library',exact:true})
    await clear.click()
    const prompt=page.getByRole('dialog',{name:'Clear library?',exact:true})
    await prompt.getByText(/Your files stay on this device/).waitFor()
    assert.equal(await prompt.getByRole('button',{name:'Cancel'}).evaluate(b=>b===document.activeElement),true)
    await page.keyboard.press('Escape')
    assert.deepEqual(await sent(page,'clearLibrary'),[])
    assert.equal(await search.inputValue(),'clear library')
    await clear.click()
    await shot(page,'clear-'+(tv?'tv':phone?'phone':'desktop'),430)
    await prompt.getByRole('button',{name:'Clear library',exact:true}).click()
    assert.deepEqual(await sent(page,'clearLibrary'),[{action:'clearLibrary'}])
    await patch(page,{library:{items:[],rows:[],shelves:[]}})
    await page.getByRole('heading',{name:'No video'}).waitFor()
    await page.close()
  }
})

test('Compact audio controls stay reachable on small windows, phones and legacy TVs',async t=>{
  for(const [w,h,tv,phone] of [[512,288,false,false],[640,360,false,false],[667,320,false,true],[854,480,true,false]]){
    const page=await launch(t,w,h,tv,phone,sharingHost(tv,phone),tv)
    await patch(page,{server:{role:'guest',items:[{id:1,title:'Night Drive',folder:'Cast',audioOnly:true}]},
      video:{...video(),id:2147483647,sharedTitle:'Night Drive',localServer:true,mediaId:1,audioOnly:true}})
    const player=page.locator('.player.is-audio')
    await player.getByRole('button',{name:'Audio quality',exact:true}).click()
    const panel=page.getByRole('dialog',{name:'Audio quality'})
    await panel.waitFor()
    await page.waitForTimeout(480)
    await shot(page,'audio-compact-'+w,0)
    await checkOneView(panel,'Audio quality '+w)
    await checkOverlaySize(panel,'Audio quality')
    const cutOff=await panel.evaluate(el=>{
      const b=el.querySelector('.panel-content').getBoundingClientRect()
      return Array.from(el.querySelectorAll('.audio-quality button')).filter(button=>{
        const r=button.getBoundingClientRect()
        return r.width&&(r.top<b.top-1||r.bottom>b.bottom+1||r.left<b.left-1||r.right>b.right+1)
      }).map(button=>button.textContent)
    })
    assert.deepEqual(cutOff,[],'Clipped audio controls at '+w+'px: '+cutOff.join(', '))
    const more=panel.getByRole('button',{name:'More options'})
    if(tv){
      await more.focus()
      await page.keyboard.press('Enter')
      await panel.getByRole('button',{name:'Fewer options'}).waitFor()
      await page.keyboard.press('ArrowDown')
      await panel.locator('[data-setting="eq"]:focus').waitFor({timeout:1500})
      await page.keyboard.press('Enter')
      await panel.locator('[aria-pressed=true]:focus').waitFor({timeout:1500})
      await page.keyboard.press('ArrowDown')
      await page.keyboard.press('ArrowDown')
      await page.keyboard.press('Enter')
      await panel.locator('[data-setting="eq"]:focus').waitFor({timeout:1500})
    }else{
      await more.click()
      await panel.locator('[data-setting="eq"]').click()
      await panel.getByRole('button',{name:'Acoustic'}).click()
    }
    assert.equal((await sent(page,'setting')).at(-1).key,'eq')
    assert.equal((await sent(page,'setting')).at(-1).index,2)
    assert.equal(await panel.getByRole('button',{name:'Fewer options'}).isVisible(),true)
    if(tv)assert.equal(await page.evaluate(()=>document.activeElement.dataset.setting),'eq')
    await page.close()
  }
})

// Exercise the flexbox fallback even when the test browser supports grid.
async function withoutGrid(page){
  await page.evaluate(async()=>{
    const sheet=[...document.styleSheets].find(s=>s.href?.endsWith('/app.css'))
    const fallback=document.createElement('style')
    fallback.textContent=(await (await fetch(sheet.href)).text())
      .replace(/@supports\s+not\s+\(display:\s*grid\)/g,'@media all')
      .replace(/display:\s*(inline-)?grid\b/g,'display:unsupported')
      .replace(/(?<![-\w])(?:row-|column-)?gap:\s*[^;}]+/g,'gap:0')
      .replace(/@supports\s+not\s+\(aspect-ratio:\s*1\)/g,'@media all')
    document.head.append(fallback)
    sheet.disabled=true
  })
}
async function checkSharePreview(panel){
  await panel.locator('.share-context-art img.art.loaded:not([hidden])').first().waitFor()
  const metrics=await panel.evaluate(async el=>{
    await Promise.all(el.getAnimations().map(a=>a.finished))
    const rect=node=>node.getBoundingClientRect()
    const mid=r=>r.y+r.height/2
    const [a,b]=[...el.querySelectorAll('.title-options button')].map(rect)
    const box=rect(el.querySelector('.title-picture'))
    return {viewport:[innerWidth,innerHeight],a,b,box,aligned:Math.abs(a.top-b.top)<=1&&Math.abs(a.width-b.width)<=1&&a.right<b.left&&
      Math.abs(a.left-box.left)<=1&&Math.abs(b.right-box.right)<=1&&box.bottom<a.top}
  })
  assert.ok(metrics.aligned,JSON.stringify(metrics))
}
test('Details library fills the empty area with Home actions and one card per show',async t=>{
  for(const [width,height,tv,phone,legacy] of [[390,844,false,true,false],[320,568,false,true,true],
    [1366,768,false,false,false],[960,540,true,false,true],[1280,720,true,false,false]]){
    const data=structuredClone(sharingHost(tv,phone))
    data.settings[0].settings.find(s=>s.key==='previews').index=0
    data.library.items[2].audioOnly=true
    data.library.items[4].stream=true
    const page=await launch(t,width,height,tv,phone,data,legacy,true)
    if(legacy)await withoutGrid(page)
    const source=page.locator('[data-rail="Continue Watching"] [data-poster="4"] .poster-face')
    await source.click()
    const rail=page.locator('.detail .detail-library')
    await rail.getByRole('heading',{name:'Movies',exact:true}).waitFor()
    assert.deepEqual(await rail.locator('h2').allTextContents(),['Movies','Series'])
    assert.equal(await rail.locator('[data-rail="Series"] .poster-face').count(),1)
    const names=await rail.locator('.poster-face').evaluateAll(cards=>cards.map(card=>card.getAttribute('aria-label')))
    assert.equal(names[0],'The Rain')
    assert.equal(names.at(-1),'Last Tide')
    assert.equal(names.length,new Set(names).size)
    assert.ok(!names.includes('Detour')&&!names.includes('Night Train')&&!names.includes('Over the Hills'))
    const rect=await rail.evaluate(async e=>{
      const sheet=e.closest('.detail')
      await Promise.all(sheet.getAnimations().map(a=>a.finished.catch(()=>{})))
      const item=e.querySelector('.poster-face').getBoundingClientRect()
      const text=e.querySelector('h2').getBoundingClientRect()
      const tracks=document.querySelector('.inline-languages').getBoundingClientRect()
      return [text.left-item.left,text.top-tracks.bottom,item.width,item.height,text.top-sheet.getBoundingClientRect().bottom,sheet.scrollTop]
    })
    assert.ok(Math.abs(rect[0])<=1&&rect[1]>=0&&rect[2]>150&&rect[4]<0&&rect[5]===0,JSON.stringify({width,rect}))
    approximate(rect[3],rect[2]*.74)
    const heading=await page.locator('.recommend-auto>h2').boundingBox()
    const tracks=await page.locator('.inline-languages').boundingBox()
    assert.ok(heading.y-tracks.y-tracks.height>=4&&heading.y-tracks.y-tracks.height<=35)
    if(!phone)assert.ok(heading.y/height>=.72&&heading.y/height<.82,JSON.stringify({width,height,heading,tracks}))
    assert.equal(await page.locator('.recommend-auto>h2').textContent(),'Recommend')
    assert.equal(await page.locator('.recommend-toggle').count(),0)
    assert.equal(await rail.locator('.poster-actions button:visible').count(),names.length*2)
    await shot(page,'first-title-'+width)
    await page.locator('.detail').evaluate(e=>e.scrollTop=Math.round(e.clientHeight*.22))
    assert.ok((await rail.locator('.poster-face').first().boundingBox()).y<height-35)
    await page.locator('.detail').evaluate(e=>e.scrollTop=e.scrollHeight)
    await shot(page,'other-titles-'+width)
    if(tv){
      await rail.getByRole('button',{name:'Info for The Rain',exact:true}).focus()
      await page.keyboard.press('ArrowRight')
      assert.equal(await page.evaluate(()=>document.activeElement.getAttribute('aria-label')),'Watch The Rain')
      await page.keyboard.press('ArrowLeft')
      await page.keyboard.press('ArrowDown')
      assert.equal(await page.evaluate(()=>document.activeElement.getAttribute('aria-label')),'Info for Last Tide')
      await page.keyboard.press('Enter')
    }else await rail.getByRole('button',{name:'Info for Last Tide',exact:true}).click()
    await page.locator('.detail.series .episode').first().waitFor()
    await rail.waitFor()
    assert.deepEqual(await rail.locator('h2').allTextContents(),['Movies'])
    assert.equal(await rail.locator('[data-poster="1"]').count(),0)
    assert.equal(await rail.locator('[data-poster="4"]').count(),1)
    assert.equal((await sent(page,'play')).length,0)
    await page.getByRole('button',{name:'Close details'}).click()
    await source.waitFor()
    await page.close()
  }
})

test('Details library is reachable from Play by remote and skips an empty Movies row',async t=>{
  for(const [width,height,legacy,onlySeries] of [[960,540,true,true],[1280,720,false,false],[854,480,true,false]]){
    const data=structuredClone(sharingHost(true,false))
    data.settings[0].settings.find(s=>s.key==='previews').index=0
    if(onlySeries){
      data.library.items[3].metadataId='film:4'
      for(const item of data.library.items)if(item.episode==null)item.metadataId='film:4'
    }
    const page=await launch(t,width,height,true,false,data,legacy,true)
    if(legacy)await withoutGrid(page)
    await page.locator('[data-rail="Continue Watching"] [data-poster="4"] .poster-face').focus()
    await page.keyboard.press('Enter')
    await page.locator('[data-detail-play]:focus').waitFor()
    const rails=page.locator('.detail-library')
    await rails.waitFor()
    assert.deepEqual(await rails.locator('h2').allTextContents(),onlySeries?['Series']:['Movies','Series'])
    await page.keyboard.press('ArrowDown')
    await page.locator('.detail .inline-languages button:focus').waitFor()
    await page.keyboard.press('ArrowDown')
    await rails.locator('[data-rail='+(onlySeries?'Series':'Movies')+'] .poster-actions button:focus').waitFor()
    if(!onlySeries)await page.keyboard.press('ArrowDown')
    await rails.locator('[data-rail=Series] .poster-actions button:focus').waitFor()
    assert.equal(await page.evaluate(()=>document.activeElement.getAttribute('aria-label')),'Info for Last Tide')
    await page.waitForFunction(()=>{
      const r=document.activeElement.getBoundingClientRect()
      return r.top>=0&&r.bottom<=innerHeight+1
    })
    await page.keyboard.press('Enter')
    await page.locator('.detail.series [data-detail-play]:focus').waitFor()
    assert.equal(await page.locator('.detail').evaluate(e=>e.scrollTop),0)
    assert.deepEqual(await sent(page,'play'),[])
    await page.close()
  }
})

test('Search Home Share retain the earlier fixed positions while More swaps credits and recommendations',async t=>{
  for(const [width,height,tv,phone,compat] of [[1917,1048,false,false,false],[1280,720,true,false,false],
    [3840,2160,true,false,true],
    [960,540,true,false,true],[854,480,true,false,true],[640,360,true,false,true],[512,288,true,false,true],
    [568,320,false,false,false],[390,844,false,true,false],[320,640,false,true,true]]){
    const data=structuredClone(sharingHost(tv,phone))
    data.settings[0].settings.find(s=>s.key==='previews').index=0
    const page=await launch(t,width,height,tv,phone,data,compat)
    if(compat)await withoutGrid(page)
    await page.route('**/matched/4/logo*',route=>route.fulfill({status:404,body:''}))
    await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'online',index:1})))
    await page.locator('[data-rail="Continue Watching"] [data-poster="4"] .poster-face').click()
    await patch(page,{streams:{...streams(),id:4},facts:{id:4,detail:richMovie}})
    await page.locator('.full-details').waitFor()
    // Wait for the opening transition itself. On a loaded TV or CI runner
    // the opening frame can be painted after a fixed delay has elapsed.
    await page.locator('.detail').evaluate(async el=>{
      await document.fonts.ready
      await Promise.all(el.getAnimations({subtree:true})
        .filter(a=>a.effect?.getTiming().iterations!==Infinity).map(a=>a.finished.catch(()=>{})))
    })
    const rail=()=>page.locator('.detail-nav button:visible').evaluateAll(buttons=>buttons.map(b=>{
      const {x,y,width,height}=b.getBoundingClientRect()
      return {label:b.getAttribute('aria-label'),x,y,width,height}
    }))
    const previous=await rail()
    assert.deepEqual(previous.map(b=>b.label),phone?[]:['Search','Home','Share'])
    if(!phone){
      const gap=height*(height<=520?.005:.0245)
      for(const [n,b] of previous.entries()){
        const ref=width>=1100&&width<=1400&&height>=650
        const cx=ref?width*.0235:Math.min(65,Math.max(32,width*.0328))
        const cy=ref?height*.334+n*height*.0755:height*.241+n*Math.min(96,Math.max(58,height*.0885))
        const aligned=width>=700?Math.abs(b.x+b.width/2-cx)<1&&Math.abs(b.y+b.height/2-cy)<1:
          Math.abs(b.x-width*.021)<1&&Math.abs(b.y-(height*.21+n*(b.height+gap)))<1
        assert.ok(aligned,JSON.stringify({width,previous}))
      }
      const play=await page.locator('.detail [data-detail-play]').boundingBox()
      const tracks=await page.locator('.detail .inline-languages').boundingBox()
      assert.ok(Math.abs(play.x-tracks.x)<1&&play.width>=96&&play.width<=224&&play.width<tracks.width*.53,
        JSON.stringify({width,play,tracks}))
      const [audio,subtitles]=await page.locator('.detail .inline-languages .language-card').evaluateAll(cards=>
        cards.map(card=>card.getBoundingClientRect().toJSON()))
      assert.ok(Math.abs(play.x-audio.left)<1&&Math.abs(tracks.x+tracks.width-subtitles.right)<1&&
        Math.abs(audio.width-subtitles.width)<1&&Math.abs(audio.top-subtitles.top)<1&&audio.right<subtitles.left,
        JSON.stringify({width,play,audio,subtitles}))
      const unlike=await page.locator('.detail .reaction-dislike').boundingBox()
      assert.ok(unlike.x+unlike.width<=width-4,JSON.stringify({width,unlike}))
      const like=await page.locator('.detail .reaction-like').boundingBox()
      assert.ok([like,unlike].every(r=>Math.abs(r.y-play.y)<=1&&Math.abs(r.height-play.height)<=1)&&
        Math.abs((unlike.x-like.x-like.width)-(like.x-play.x-play.width))<=1,JSON.stringify({width,play,like,unlike}))
      // Opening with a pointer suppresses the remote outline. Move back to
      // Play with the D-pad and measure its painted edges after motion settles.
      if(tv){
        await page.locator('.detail .reaction-like').focus()
        await page.keyboard.press('ArrowLeft')
        const focused=await page.locator('.detail [data-detail-play]:focus').evaluate(async button=>{
          await new Promise(resolve=>requestAnimationFrame(resolve))
          await Promise.all(button.getAnimations().map(a=>a.finished.catch(()=>{})))
          const box=s=>button.closest('.detail').querySelector(s).getBoundingClientRect()
          const p=button.getBoundingClientRect(),style=getComputedStyle(button)
          const ring=parseFloat(style.outlineWidth)+parseFloat(style.outlineOffset)
          return {ring,left:p.left-box('.inline-languages button:first-child').left,
            width:p.width,
            clearance:box('.reaction-like').left-p.right-ring}
        })
        assert.ok(focused.ring>0&&focused.clearance>=2&&Math.abs(focused.left)<1&&Math.abs(focused.width-play.width)<1,
          JSON.stringify({width,focused}))
        await page.keyboard.press('ArrowRight')
        await page.locator('.detail .reaction-like:focus').waitFor()
        await page.keyboard.press('ArrowRight')
        await page.locator('.detail .reaction-dislike:focus').waitFor()
      }
    }
    const toggle=page.locator('.recommend-toggle')
    assert.equal((await toggle.textContent()).trim(),'More')
    const checkBackdrop=async blurred=>{
      const art=page.locator('.film-backdrop .detail-art')
      await art.evaluate(async el=>Promise.all(el.getAnimations({subtree:true})
        .filter(a=>a.effect?.getTiming().iterations!==Infinity).map(a=>a.finished.catch(()=>{}))))
      const frame=await art.evaluate(el=>{
        const {width,height,x,y}=el.getBoundingClientRect()
        const image=el.querySelector('.art')
        return {width,height,x,y,filter:image&&getComputedStyle(image).filter}
      })
      assert.ok(Math.abs(frame.x)<1&&Math.abs(frame.y)<1&&Math.abs(frame.width-width)<2&&
        Math.abs(frame.height-height)<2,JSON.stringify({width,height,frame}))
      if(frame.filter)assert.ok(!frame.filter.includes('blur('),JSON.stringify(frame))
      if(blurred)assert.ok(await page.locator('.recommend-episodes').evaluate(el=>getComputedStyle(el,'::before').backdropFilter.includes('blur(')))
    }
    await checkBackdrop(false)
    if(!phone&&(tv||width>=900))assert.equal(await page.locator('.detail-head [aria-label="More options"]').count(),0)
    await shot(page,'credits-'+width,90)
    if(tv){
      await page.locator('.detail .inline-languages button').first().focus()
      await page.keyboard.press('ArrowDown')
      await page.locator('.recommend-toggle:focus').waitFor()
      await page.keyboard.press('Enter')
    }else await toggle.click()
    await page.locator('.recommend-episodes').waitFor()
    assert.equal(await page.locator('.full-details').count(),0)
    assert.equal((await toggle.textContent()).trim(),'Less')
    assert.equal(await page.locator('.recommend-episodes .seasons').count(),0)
    await page.getByRole('heading',{name:'Recommend',exact:true}).waitFor()
    const recommend=page.locator('.recommend-track .episode-list')
    assert.ok(await recommend.getByRole('button',{name:'Last Tide',exact:true}).count())
    assert.ok(await recommend.getByRole('button',{name:'The Rain',exact:true}).count())
    if(!phone&&!tv&&width===1917){
      const right=page.getByRole('button',{name:'More titles',exact:true})
      const left=page.getByRole('button',{name:'Previous titles',exact:true})
      await page.waitForFunction(()=>{
        const track=document.querySelector('.recommend-track')
        const frame=track.querySelector('.episode-frame').getBoundingClientRect()
        const arrow=track.querySelector('.rail-arrow.next').getBoundingClientRect()
        return Math.abs(frame.top+frame.height/2-arrow.top-arrow.height/2)<2
      })
      // Measure after the opening scroll and frame resize have settled.
      await page.waitForFunction(()=>{
        const track=document.querySelector('.recommend-track')
        const f=track.querySelector('.episode-frame').getBoundingClientRect()
        const a=track.querySelector('.rail-arrow.next').getBoundingClientRect()
        const y=f.y+f.height/2
        const stable=Math.abs(y-a.y-a.height/2)<2 && Math.abs(y-window.lastFrameCenter)<.1
        window.lastFrameCenter=y
        window.centerFrames=stable?(window.centerFrames||0)+1:0
        return window.centerFrames>=5
      })
      const frame=await recommend.locator('.episode-frame').first().boundingBox()
      const arrow=await right.boundingBox()
      const placement=await right.evaluate(b=>{
        const parent=b.parentElement, track=parent.parentElement
        const frame=track.querySelector('.episode-frame')
        const box=e=>[e.getBoundingClientRect().top,e.getBoundingClientRect().height]
        const css=getComputedStyle(b)
        return {button:box(b),parent:box(parent),track:box(track),frame:box(frame),style:parent.style.top,transform:css.transform,top:css.top,marginTop:css.marginTop}
      })
      assert.ok(Math.abs((placement.frame[0]+placement.frame[1]/2)-(placement.button[0]+placement.button[1]/2))<2,JSON.stringify({frame,arrow,placement}))
      assert.equal(await left.count(),0)
      await right.click()
      await left.waitFor()
      await page.waitForFunction(()=>document.querySelector('.recommend-track .episode-list').scrollLeft>4)
      await shot(page,'recommend-scrolled-desktop',420)
      await left.click()
      await left.waitFor({state:'hidden'})
    }
    if(tv){
      const cards=page.locator('.detail .inline-languages .language-card')
      const bounds=()=>cards.evaluateAll(nodes=>nodes.map(el=>{
        const {x,width,height}=el.getBoundingClientRect()
        return {x,width,height}
      }))
      const initial=await bounds()
      assert.equal(initial.length,2)
      for(const [i,card] of (await cards.all()).entries()){
        await card.focus()
        const ring=await card.evaluate(el=>{
          const css=getComputedStyle(el)
          return {outside:parseFloat(css.outlineWidth)+parseFloat(css.outlineOffset),inside:css.boxShadow.includes('inset'),focused:el===document.activeElement}
        })
        assert.ok(ring.focused&&ring.inside&&ring.outside<=0,JSON.stringify({width,ring}))
        assert.deepEqual(await bounds(),initial)
        if(evidence&&[960,1280].includes(width)){
          await card.evaluate(el=>el.scrollIntoView({block:'center',behavior:'instant'}))
          await page.waitForTimeout(400)
          const b=await page.locator('.detail .inline-languages').boundingBox()
          const clip={x:b.x-10,y:b.y-8,width:b.width+20,height:b.height+18}
          await page.screenshot({path:join(evidence,'focus-'+width+'-'+(i?'subs':'audio')+'.png'),clip})
        }
      }
      await toggle.focus()
      await page.keyboard.press('ArrowDown')
      await page.locator('.recommend-episodes .episode:focus').waitFor()
    }
    await page.waitForFunction(()=>document.querySelector('.recommend-episodes .episode').getBoundingClientRect().bottom<=innerHeight+1)
    await checkBackdrop(true)
    await shot(page,'more-'+width)
    const overlap=await page.locator('.detail').evaluate(el=>{
      const rects=selector=>[...el.querySelectorAll(selector)].map(b=>b.getBoundingClientRect())
        .filter(r=>r.width&&r.bottom>0&&r.top<innerHeight)
      const actions=rects('.detail-actions button,.inline-languages button,.recommend-toggle')
      return rects('.detail-head button').some(r=>actions.some(a=>
        r.left<a.right&&r.right>a.left&&r.top<a.bottom&&r.bottom>a.top))
    })
    assert.equal(overlap,false,'Header overlaps the controls at '+width)
    assert.deepEqual(await rail(),previous)
    await toggle.click()
    await page.locator('.full-details').waitFor()
    assert.equal(await page.locator('.recommend-episodes').count(),0)
    assert.equal((await toggle.textContent()).trim(),'More')
    await shot(page,'less-restores-details-'+width,250)
    await checkBackdrop(false)
    assert.deepEqual(await rail(),previous)
    // Toggle again on the next frame, while the entrance animation is still running.
    const states=await toggle.evaluate(async button=>{
      const result=[]
      for(let i=0;i<4;i++){
        button.click()
        await new Promise(resolve=>requestAnimationFrame(resolve))
        result.push(button.getAttribute('aria-expanded'))
      }
      return result
    })
    assert.deepEqual(states,['true','false','true','false'])
    await toggle.click()
    await page.locator('.recommend-episodes').waitFor()
    await page.locator('.detail [aria-label="Close details"]').click()
    await page.locator('.detail').waitFor({state:'detached'})
    assert.equal((await sent(page,'play')).length,0)
    await page.close()
  }
})

test('Portrait Play stays compact beside reactions, aligned with Audio and the trailing Share button',async t=>{
  for(const [w,h,compat] of [[320,568,true],[360,640,false],[360,720,true],[390,844,false],[412,915,false],[441,758,false]]){
    const data=structuredClone(sharingHost(false,true))
    data.device.subtitleFile=true
    data.library.items[3].position=0
    data.settings[0].settings.find(s=>s.key==='previews').index=0
    const page=await launch(t,w,h,false,true,data,compat,true)
    if(compat)await withoutGrid(page)
    await page.locator('[data-rail="Continue Watching"] [data-poster="4"] .poster-face').click()
    await patch(page,{streams:{...streams(),id:4,audio:[],subtitles:[]}})
    await page.locator('.recommend-auto h2').first().waitFor()
    await page.mouse.move(0,0)
    const pos=await page.locator('.detail').evaluate(async el=>{
      await Promise.all(el.getAnimations({subtree:true}).filter(a=>a.effect.getTiming().iterations!==Infinity).map(a=>a.finished.catch(()=>{})))
      const rect=s=>el.querySelector(s).getBoundingClientRect()
      const play=rect('[data-detail-play]'),like=rect('.reaction-like'),unlike=rect('.reaction-dislike'),share=rect('.title-share')
      const audio=rect('.inline-languages button:first-child'),subs=rect('.inline-languages button:last-child')
      const center=b=>(b.left+b.right)/2
      const middle=b=>(b.top+b.bottom)/2
      const differences=[play.left-audio.left,(like.left-play.right)-(unlike.left-like.right),
        share.right-subs.right,play.left-(innerWidth-subs.right),center(rect('h1'))-innerWidth/2,
        audio.top-subs.top,audio.bottom-subs.bottom,...[like,unlike,share].map(b=>middle(b)-middle(play)),
        rect('.recommend-auto h2').left-play.left,rect('.detail-library .poster-face').left-play.left]
      return {differences,play:play.height,width:play.width,tracks:audio.height,gap:audio.top-play.bottom,
        space:Math.min(like.left-play.right,unlike.left-like.right,share.left-unlike.right),overflow:el.scrollWidth-el.clientWidth}
    })
    assert.ok(pos.differences.every(d=>Math.abs(d)<1.1)&&pos.gap>=6&&pos.gap<=18&&pos.space>=3&&pos.overflow<2,JSON.stringify({w,h,pos}))
    assert.ok(pos.width>=96&&pos.width<=118&&pos.play>=44&&pos.play<=45&&pos.tracks>=54&&pos.tracks<=68,JSON.stringify({w,h,pos}))
    await shot(page,'play-tracks-'+w+'x'+h,50)
    for(const [label,position,finished] of [['Resume',42000,false],['Play again',0,true]]){
      const library=structuredClone(data.library)
      Object.assign(library.items[3],{position,finished})
      await patch(page,{library})
      const cta=page.locator('.detail [data-detail-play]')
      await cta.filter({hasText:label}).waitFor()
      assert.equal((await cta.textContent()).trim(),label)
      const dims=await cta.evaluate(b=>{
        const like=b.parentElement.querySelector('.reaction-like').getBoundingClientRect()
        const dislike=b.parentElement.querySelector('.reaction-dislike').getBoundingClientRect()
        const share=b.parentElement.querySelector('.title-share').getBoundingClientRect()
        return {clipped:b.scrollWidth>b.clientWidth+1,gap:Math.min(like.left-b.getBoundingClientRect().right,
          dislike.left-like.right,share.left-dislike.right),width:b.offsetWidth,end:share.right}
      })
      assert.ok(!dims.clipped&&dims.gap>=3&&dims.width<=154&&dims.end<=w-8,JSON.stringify({w,label,dims}))
    }
    await page.close()
  }
})

test('Continue Watching progress stays white with or without a custom accent',async t=>{
  const page=await launch(t,1366,768)
  const colors=()=>page.locator('[data-rail="Continue Watching"] .progress i').evaluateAll(list=>list.map(e=>getComputedStyle(e).backgroundColor))
  assert.deepEqual(await colors(),['rgb(255, 255, 255)','rgb(255, 255, 255)'])
  await page.evaluate(()=>document.documentElement.style.setProperty('--accent','#e811ff'))
  assert.deepEqual(await colors(),['rgb(255, 255, 255)','rgb(255, 255, 255)'])
  await shot(page,'timeline-white',420)
  if(existsSync(join(build,'compat','app.js'))){
    const tv=await launch(t,960,540,true,false,host(true,false),true)
    await tv.locator('.top-tabs').getByText('Movies',{exact:true}).click()
    const card=tv.locator('.grid [data-poster="4"]')
    await card.locator('.art.loaded:not([hidden])').first().waitFor()
    await tv.evaluate(()=>document.documentElement.style.setProperty('--red','#ff9400'))
    assert.equal(await card.locator('.progress i').evaluate(el=>getComputedStyle(el).backgroundColor),'rgb(255, 255, 255)')
    await tv.close()
  }
})

test('Details library only opens automatically with both artwork and credits absent',async t=>{
  for(const missing of [false,true]){
    const page=await launch(t,390,844,false,true)
    if(missing)await page.route('**/art/4/portrait',route=>route.fulfill({status:404,body:''}))
    await page.locator('[data-rail="Continue Watching"] [data-poster="4"] .poster-face').click()
    const rail=page.locator('.detail .detail-library')
    if(missing)await rail.waitFor()
    else await page.locator('.recommend-toggle').waitFor()
    await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'online',index:1})))
    await patch(page,{facts:{id:4,detail:{description:'A test film',cast:'Test performer',rating:'',genres:'Drama',year:'',episodes:[]}}})
    await page.locator('.title-extra').waitFor()
    await page.locator('.detail-art img'+(missing?'[hidden]':'.loaded')).waitFor({state:'attached'})
    await rail.waitFor({state:'detached'})
    await page.getByRole('button',{name:'More',exact:true}).waitFor()
    if(missing){
      await patch(page,{library:{items:[items[3]],rows:[{entries:[0],current:0}],shelves:[{title:'Local',rows:[0]}]}})
      await rail.waitFor({state:'detached'})
      await page.locator('.recommend-toggle').waitFor({state:'detached'})
      await page.locator('.detail [data-detail-play]').waitFor()
    }
  }
})

test('Details library appears on a short scroll with no posters or credits offline',async t=>{
  for(const [width,height,legacy,top,bottom] of [[360,640,false,64,0],[320,568,true,0,0],[390,844,false,47,34],[412,732,false,35,24]]){
    const data=sharingHost(false,true)
    const page=await launch(t,width,height,false,true,data,legacy)
    if(legacy)await withoutGrid(page)
    await page.evaluate(([top,bottom])=>{
      document.documentElement.style.setProperty('--safe-t',top+'px')
      document.documentElement.style.setProperty('--safe-b',bottom+'px')
    },[top,bottom])
    // Supply new library IDs so this exercise cannot reuse any Home art.
    await page.route('**/art/**',route=>route.fulfill({status:404,body:''}))
    const updated=structuredClone(data.library)
    updated.items.forEach(item=>{item.id+=300;item.position=0})
    updated.items[1].title='A very long movie name from the library'
    await patch(page,{library:updated})
    await page.locator('.browse-page [data-poster="304"] .poster-face').first().click()
    const rail=page.locator('.detail-library')
    await rail.locator('.poster-face').first().waitFor()
    await page.waitForFunction(()=>document.querySelector('.detail-art img.art[hidden]'))
    await shot(page,'offline-first-'+width)
    await page.locator('.detail').evaluate(el=>Promise.all(el.getAnimations().map(a=>a.finished.catch(()=>{}))))
    // A vertical swipe starting over the title must scroll, not dismiss.
    const cdp=await page.context().newCDPSession(page)
    const title=await page.locator('.detail h1').boundingBox()
    const touch=(type,offset=0)=>cdp.send('Input.dispatchTouchEvent',{type,touchPoints:type==='touchEnd'?[]:
      [{x:width/2,y:title.y+title.height/2-height*offset}]})
    await touch('touchStart')
    for(let n=1;n<=10;n++)await touch('touchMove',n*.025)
    await page.waitForTimeout(160)
    await touch('touchEnd')
    await page.waitForFunction(()=>document.querySelector('.detail-library .poster-face').getBoundingClientRect().top<innerHeight-35)
    assert.equal(await page.locator('.detail .detail-actions').isVisible(),true)
    await page.waitForFunction(()=>document.querySelector('.detail-art img.art[hidden]')&&
      document.querySelectorAll('.detail-library .poster-surface img.art[hidden]').length>=2)
    await shot(page,'offline-scroll-'+width)
    await page.locator('.detail').evaluate(e=>e.scrollTop=e.scrollHeight)
    await shot(page,'offline-recommendations-'+width)
    const m=await rail.evaluate(async node=>{
      await Promise.all(document.querySelector('.detail').getAnimations({subtree:true}).filter(a=>
        a.effect.getTiming().iterations!==Infinity).map(a=>a.finished.catch(()=>{})))
      const card=node.querySelector('.poster-surface')
      const rect=sel=>card.querySelector(sel).getBoundingClientRect()
      const second=node.querySelectorAll('.poster-surface')[1].getBoundingClientRect()
      return {clearance:document.querySelector('.detail-actions').getBoundingClientRect().top-
          document.querySelector('.detail-head').getBoundingClientRect().bottom,
        bottom:card.getBoundingClientRect().bottom,space:second.left-card.getBoundingClientRect().right,
        gap:rect('.poster-copy').top-rect('.cover-mark').bottom,
        actions:card.closest('.poster').querySelector('.poster-actions').getBoundingClientRect().top-rect('.poster-copy').bottom,
        wasScrolled:node.closest('.detail').scrollTop>0}
    })
    assert.ok(m.clearance>=5&&m.bottom<=height-3&&m.space>=7&&m.gap>=1&&m.actions>=2&&m.wasScrolled,JSON.stringify({width,m}))
    await page.locator('.detail').evaluate(e=>e.scrollTop=0)
    await page.locator('.detail-actions [aria-label=Share]').click()
    await page.waitForFunction(()=>{
      const rect=s=>document.querySelector(s)?.getBoundingClientRect()
      const menu=rect('.panel'),icon=rect('.detail-actions .title-share')
      return menu&&icon&&Math.abs(menu.bottom-icon.top+8)<2
    })
    await page.close()
  }
})

test('Details library scrolling keeps a long title clear of Close and Cast on a cutout phone',async t=>{
  const data=structuredClone(sharingHost(false,true))
  data.library.items[3].title='An unusually long local title with a second line'
  const page=await launch(t,360,640,false,true,data)
  await page.route('**/art/4/portrait',route=>route.fulfill({status:404,body:''}))
  await page.evaluate(()=>document.documentElement.style.setProperty('--safe-t','64px'))
  await page.locator('[data-rail="Continue Watching"] [data-poster="4"] .poster-face').click()
  const sheet=page.locator('.detail')
  await sheet.locator('.detail-library').waitFor()
  const gaps=await sheet.evaluate(async el=>{
    await Promise.all(el.getAnimations().map(a=>a.finished.catch(()=>{})))
    const result=[]
    for(const portion of [0,.1,.25,.5,.75,1,0]){
      el.scrollTop=portion*el.scrollHeight
      await new Promise(requestAnimationFrame)
      const box=s=>el.querySelector(s).getBoundingClientRect()
      result.push(box('h1').top-box('.detail-head').bottom)
    }
    return result
  })
  assert.ok(gaps.every(n=>n>8),JSON.stringify(gaps))
  await sheet.getByRole('button',{name:'Close details'}).click()
  await sheet.waitFor({state:'detached'})
  assert.deepEqual(await sent(page,'play'),[])
})

test('Landscape phones keep title actions, Share and both library rows clear of a cutout on either side',async t=>{
  for(const [width,height,notch,bottom,legacy,large] of [[844,390,47,21,false,false],[812,375,44,20,false,true],
      [568,320,25,12,false,false],[640,320,25,12,true,true]]){
    const data=sharingHost(false,true)
    if(large)data.settings[0].settings.push({key:'interfaceSize',label:'Text size',index:2,values:['Default','Small','Large']})
    const page=await launch(t,width,height,false,true,data,legacy)
    if(legacy)await withoutGrid(page)
    const cdp=await page.context().newCDPSession(page)
    const rotate=async(left,right)=>{
      await cdp.send('Emulation.setSafeAreaInsetsOverride',{insets:{top:0,bottom,left,right}})
      await page.evaluate(()=>screen.orientation.dispatchEvent(new Event('change')))
      await page.waitForFunction(left=>Math.abs(document.querySelector('.app').getBoundingClientRect().left-left)<1,left)
    }
    const checkEdges=async(left,right)=>{
      const positions=await page.locator('.detail-head button,.detail-nav button,.detail-actions button,.inline-languages button')
        .evaluateAll(buttons=>buttons.map(b=>b.getBoundingClientRect()).filter(b=>b.width).map(b=>[b.left,b.right]))
      assert.ok(positions.length>=8&&positions.every(([l,r])=>l>=left&&r<=width-right),JSON.stringify({width,left,right,positions}))
    }
    await rotate(notch,0)
    await page.route('**/art/4/*',route=>route.fulfill({status:404,body:''}))
    await page.locator('[data-rail="Continue Watching"] [data-poster="4"] .poster-face').click()
    await page.locator('.detail-library h2').first().waitFor()
    await checkEdges(notch,0)
    await page.locator('.detail-nav [aria-label=Share]').click()
    const share=page.locator('.panel[aria-label="Share"]')
    await share.waitFor()
    for(const [left,right] of [[notch,0],[0,notch]]){
      await rotate(left,right)
      await checkEdges(left,right)
      await share.evaluate(el=>Promise.all(el.getAnimations().map(a=>a.finished)))
      await page.waitForFunction(([left,right,bottom])=>{
        const panel=document.querySelector('.panel[aria-label=Share]').getBoundingClientRect()
        const icon=document.querySelector('.detail-nav [aria-label=Share]').getBoundingClientRect()
        const gap=panel.left-icon.right
        return Math.abs(gap-Math.max(8,icon.width*.28))<2&&panel.right<=innerWidth-right&&panel.left>=left&&
          panel.bottom<=innerHeight-bottom+.02
      },[left,right,bottom])
      await shot(page,'cutout-share-'+width+'-'+(left?'left':'right'))
    }
    await share.getByRole('button',{name:/^Close/}).click()
    await share.waitFor({state:'detached'})
    await page.setViewportSize({width:height,height:width})
    await cdp.send('Emulation.setSafeAreaInsetsOverride',{insets:{top:notch,bottom:12,left:0,right:0}})
    await page.waitForFunction(notch=>{
      const close=document.querySelector('.detail-head [aria-label="Close details"]')
      return close&&close.getBoundingClientRect().top>=notch
    },notch)
    await page.setViewportSize({width,height})
    await rotate(notch,0)
    await page.locator('.detail').evaluate(e=>e.scrollTop=e.scrollHeight)
    for(const group of ['Movies','Series']){
      const section=page.locator('.detail-library [data-rail='+group+']')
      const first=await section.locator('.poster-face').first().boundingBox()
      const heading=await section.locator('h2').boundingBox()
      assert.ok(first.x>notch&&Math.abs(first.x-heading.x)<1.5)
    }
    assert.deepEqual(await sent(page,'play'),[])
    await page.close()
  }
})

test('Title Share opens beside the left toolbar on laptops and TV',async t=>{
  for(const [width,height,tv,compat,large] of [[1366,768,false,false,false],[1920,1080,false,false,true],
    [960,540,true,false,false],[960,540,true,true,true],[854,480,true,true,false],[640,360,true,true,true],
    [1280,720,true,false,false],[512,288,false,false,false]]){
    const data=sharingHost(tv,false)
    if(large)data.settings[0].settings.push({key:'interfaceSize',label:'Text size',index:2,values:['Default','Small','Large']})
    const page=await launch(t,width,height,tv,false,data,compat)
    if(compat)await withoutGrid(page)
    await page.locator('[data-rail="Continue Watching"] [data-poster="4"] .poster-face').click()
    const button=page.locator('.detail-nav [aria-label="Share"]')
    await button.click()
    const panel=page.getByRole('dialog',{name:'Share',exact:true})
    await panel.locator('.share-context').waitFor()
    await checkSharePreview(panel)
    await shot(page,'side-share-'+(tv?'tv':'windows')+'-'+width+(compat?'-compat':''),480)
    const m=await panel.evaluate(async el=>{
      await Promise.all(el.getAnimations().map(a=>a.finished))
      const b=document.querySelector('.detail-nav [aria-label=Share]').getBoundingClientRect()
      const content=el.querySelector('.panel-content')
      const header=el.querySelector('.panel-header')
      const rows=[...content.querySelectorAll('.title-options button')]
      return {side:el.dataset.anchored,gap:el.offsetLeft-b.right,
        delta:el.offsetTop+header.offsetTop+header.offsetHeight/2-b.top-b.height/2,
        bottom:el.offsetTop+el.offsetHeight,right:el.offsetLeft+el.offsetWidth,
        overflow:content.scrollHeight-content.clientHeight,rows:rows.map(r=>r.scrollWidth-r.clientWidth),
        widths:rows.map(r=>r.offsetWidth),gapBetween:rows[1].getBoundingClientRect().left-rows[0].getBoundingClientRect().right}
    })
    const report=JSON.stringify({width,height,tv,compat,m})
    assert.ok(m.side==='right'&&m.gap>=7&&m.gap<=28&&m.bottom<=height-7&&m.right<=width-7,report)
    assert.ok(m.overflow<=1&&m.rows.length===2&&m.rows.every(x=>x<=1),report)
    assert.ok(m.widths.every(x=>Math.abs(x-m.widths[0])<=1)&&m.gapBetween>=4,report)
    if(m.bottom<height-15)assert.ok(Math.abs(m.delta)<=2,report)
    await page.keyboard.press('Escape')
    await panel.waitFor({state:'detached'})
    await page.close()
  }
})

test('Phone Home keeps Share in the header when posters and safe areas change',async t=>{
  const issues=[]
  for(const [width,height,compat,layout,safe] of [[280,420,true,1,27],[288,512,true,1,27],
    [320,420,false,1,27],[320,480,true,1,24],[320,480,true,0,24],
    [360,640,false,1,0],[390,844,false,1,30],[390,844,false,0,30],[320,568,false,1,0]]){
    const data=sharingHost(false,true)
    data.settings[0].settings[0].index=layout
    data.settings[0].settings.push({key:'interfaceSize',label:'Text size',index:2,values:['Default','Small','Large']})
    const page=await launch(t,width,height,false,true,data,compat)
    if(compat)await withoutGrid(page)
    await page.evaluate(top=>{
      document.documentElement.style.setProperty('--safe-t',top+'px')
      document.documentElement.style.setProperty('--safe-b',top?'16px':'0px')
    },safe)
    const icon=page.locator('.navbar [aria-label=Share]')
    assert.equal(await page.locator('.hero [aria-label=Share]').count(),0)
    await icon.click()
    const panel=page.getByRole('dialog',{name:'Share',exact:true})
    await panel.locator('.server-entry').nth(1).waitFor()
    await shot(page,'phone-home-share-'+width+'-'+height+'-'+layout,430)
    const m=await panel.evaluate(async el=>{
      await Promise.all(el.getAnimations().map(a=>a.finished))
      const r=el.getBoundingClientRect(),button=document.querySelector('.navbar [aria-label=Share]').getBoundingClientRect()
      const c=el.querySelector('.panel-content')
      return {gap:r.top-button.bottom,x:r.left,right:r.right,y:r.top,overflow:c.scrollHeight-c.clientHeight,
        h:r.height,w:r.width,visible:button.top}
    })
    if(Math.abs(m.gap-8)>1||m.x<7||m.right>width-7||m.y<safe-1||m.overflow>1||m.h>height/2+1)
      issues.push({width,height,layout,compat,safe,m})
    await page.close()
  }
  assert.deepEqual(issues,[])
})

test('Rotating an open Share preview follows the phone toolbar without covering it',async t=>{
  for(const compat of [false,true]){
    const data=sharingHost(false,true)
    data.library={...data.library,items:data.library.items.map(item=>item.id===4?
      {...item,title:'A Day at the Beach and a Very Long Drive Home · பகுதி ஒன்று'}:item)}
    const page=await launch(t,320,568,false,true,data,compat)
    if(compat)await withoutGrid(page)
    await page.locator('[data-rail="Continue Watching"] [data-poster="4"] .poster-face').click()
    await page.locator('.detail-actions [aria-label="Share"]').click()
    const panel=page.getByRole('dialog',{name:'Share',exact:true})
    await checkSharePreview(panel)
    for(const [width,height] of [[568,320],[844,390],[390,844],[480,320],[320,480]]){
      await page.setViewportSize({width,height})
      await page.waitForFunction(side=>{
        const popup=document.querySelector('.panel[aria-label="Share"]')
        const opener=document.querySelector((side?'.detail-nav':'.detail-actions')+' [aria-label=Share]')
        if(!popup||!opener||popup.dataset.anchored!==(side?'right':'above'))return false
        const r=popup.getBoundingClientRect(),button=opener.getBoundingClientRect()
        return r.left>=6&&r.top>=6&&r.right<=innerWidth-6&&r.bottom<=innerHeight-6&&
          (side?r.left>=button.right+6:r.bottom<=button.top-6)
      },width>height,{timeout:3000}).catch(async err=>{
        const info=await panel.evaluate(el=>({side:el.dataset.anchored,
          sheet:el.getBoundingClientRect().toJSON(),
          anchor:document.querySelector('.detail [aria-label=Share]')?.getBoundingClientRect().toJSON()}))
        throw new Error(JSON.stringify({width,height,compat,info}),{cause:err})
      })
      await checkSharePreview(panel)
      assert.ok(await panel.locator('.panel-content').evaluate(e=>e.scrollHeight-e.clientHeight<=1))
    }
    await page.close()
  }
})

test('Short phone Cast and title Share show every row without scrolling',async t=>{
  for(const [width,height,compat,large] of [[320,480,false,false],[320,480,true,true],[320,641,false,true],[375,812,false,true]]){
    const initial=sharingHost(false,true)
    if(large)initial.settings[0].settings.push({key:'interfaceSize',label:'Text size',index:2,values:['Default','Small','Large']})
    const page=await launch(t,width,height,false,true,initial,compat)
    if(compat)await withoutGrid(page)
    const check=async name=>{
      const panel=page.getByRole('dialog',{name,exact:true})
      const count=name==='Share'?2:3
      await panel.locator('.share-menu .server-entry,.share-menu .title-options button').nth(count-1).waitFor()
      if(name==='Share')await checkSharePreview(panel)
      await shot(page,'short-'+name+(compat?'-legacy':'')+(height===480?'':'-'+height),420)
      const metrics=await panel.evaluate(el=>{
        const content=el.querySelector('.panel-content')
        const rows=[...content.querySelectorAll('.share-menu .server-entry,.share-menu .title-options button')]
        return {overflow:content.scrollHeight-content.clientHeight,height:el.offsetHeight,
          targets:rows.map(row=>row.offsetHeight),widths:rows.map(row=>row.scrollWidth-row.clientWidth)}
      })
      assert.equal(metrics.targets.length,count)
      assert.ok(metrics.overflow<=1&&metrics.height<=height/2+1&&metrics.targets.every(h=>h>=44)&&
        metrics.widths.every(w=>w<=1),JSON.stringify({name,height,compat,metrics}))
    }
    await page.locator('.navbar [aria-label=Cast]').click()
    await check('Cast')
    await page.keyboard.press('Escape')
    await page.locator('[data-rail="Continue Watching"] [data-poster="4"] .poster-face').click()
    await page.locator('.detail [aria-label="Share"]').click()
    await check('Share')
    await page.close()
  }
})
test('TV remote digits and keypad pair Local Share, Receive Cast and Watch Party without losing leading zeroes',async t=>{
  for(const compat of [false,true])for(const flow of ['share','cast','party']){
    const page=await launch(t,compat?960:1280,compat?540:720,true,false,sharingHost(true,false),compat)
    if(compat)await withoutGrid(page)
    if(flow==='share'){
      await page.locator('.browse-page [aria-label=Share]').click()
      await page.getByRole('button',{name:/Find a server/}).click()
    }else if(flow==='cast'){
      await page.locator('.navbar [aria-label="Cast"]').click()
      await page.getByRole('button',{name:'Receive Cast',exact:true}).click()
    }else{
      await page.locator('.navbar [aria-label=Share]').click()
      await page.getByRole('button',{name:'Watch Party',exact:true}).click()
      await page.getByRole('dialog',{name:'Watch Party'}).waitFor()
    }
    const room='F0A9CD',party=flow==='party'
    await patch(page,party?{nearby:{rooms:[room]}}:{server:{role:'off',rooms:[room]}})
    const field=page.getByRole('textbox',{name:party?'Pairing code':'Server code'})
    const form=page.locator('.pair-form')
    await field.waitFor()
    await shot(page,'keypad-ready-'+flow+(compat?'-legacy':''),450)
    const initial=await form.evaluate(el=>{
      const viewport=el.closest('.panel-content').getBoundingClientRect()
      const frame=el.getBoundingClientRect()
      return {top:frame.top-viewport.top,bottom:viewport.bottom-frame.bottom,focus:el.querySelector('input')===document.activeElement}
    })
    assert.ok(initial.focus&&initial.top>=-1&&initial.bottom>=-1,JSON.stringify({flow,compat,initial}))
    const keys=await form.locator('.code-pad button').evaluateAll(buttons=>buttons.map(b=>({
      x:b.offsetLeft,y:b.offsetTop,width:b.offsetWidth,label:b.textContent
    })).sort((a,b)=>a.y-b.y||a.x-b.x))
    assert.equal(new Set(keys.map(k=>k.y)).size,2)
    assert.deepEqual(keys.map(k=>k.label),['1','2','3','4','5','Clear','6','7','8','9','0','⌫'])
    assert.ok(keys.every((k,i)=>k.width>=36&&(i<6||Math.abs(k.x-keys[i-6].x)<=1)))
    assert.equal((await sent(page,'pairInput')).at(-1)?.active,true)
    await page.evaluate(()=>{for(const key of '00018192')window.playerEvent({key})})
    assert.equal(await field.inputValue(),'00018192')
    await form.getByRole('button',{name:'Clear',exact:true}).click()
    await form.locator('.code-pad button').first().focus()
    await page.keyboard.press('0')
    await page.keyboard.press('4')
    assert.equal(await field.inputValue(),'04')
    const press=async name=>{
      const key=form.getByRole('button',{name,exact:true})
      await key.focus()
      await page.keyboard.press('Enter')
    }
    await press('Delete last digit')
    assert.equal(await field.inputValue(),'0')
    await press('Clear')
    assert.equal(await field.inputValue(),'')
    await press('0')
    await press('1')
    assert.equal(await form.locator('[type=submit]').isDisabled(),true)
    await field.focus()
    await page.keyboard.type('234567')
    assert.equal(await field.inputValue(),'01234567')
    await shot(page,'code-'+flow+'-'+(compat?'tv7':'tv'),350)
    const buttons=await form.locator('button').evaluateAll(nodes=>nodes.map(node=>{
      const r=node.getBoundingClientRect()
      return [r.x,r.y,r.right,r.bottom,node.scrollWidth-node.clientWidth]
    }))
    assert.equal(buttons.length,13)
    for(const [left,top,right,bottom,overflow] of buttons){
      assert.ok(left>=0&&right<=(compat?960:1280)&&top>=0&&bottom<=(compat?540:720)&&overflow<=2,JSON.stringify({compat,flow,buttons}))
    }
    await field.press('Enter')
    const action=party?'join':'serverJoin'
    assert.deepEqual(await sent(page,action),[{action,room,code:'01234567'}])
    assert.equal(await field.inputValue(),'')
    await page.keyboard.press('Escape')
    await form.waitFor({state:'detached'})
    assert.equal((await sent(page,'pairInput')).at(-1)?.active,false)
    await page.close()
  }
})

test('Mobile Search and Settings stay on the bottom bar and keep the chosen accent across screens',async t=>{
  for(const [w,h,layout,compat] of [[320,600,0,true],[412,870,0,false],[320,650,1,false],[360,780,1,true],[375,812,1,false],[390,844,1,false],[740,360,0,false],[844,390,1,true]]){
    const data=sharingHost(false,true)
    data.settings[0].settings[0].index=layout
    data.settings[0].settings.push({key:'accent',label:'Accent colour',index:1,values:['Red','#58D7A3']})
    const page=await launch(t,w,h,false,true,data,compat)
    const title=page.locator('.full-title:visible')
    if(await title.count()){
      const banner=await title.boundingBox()
      const tools=await page.locator('.navbar .trailing').boundingBox()
      assert.ok(banner.x+banner.width<=tools.x)
    }
    if(h>w){
      const share=page.locator('.navbar [aria-label=Share]')
      await share.waitFor()
      assert.equal(await page.locator('.hero [aria-label=Share]').count(),0)
      assert.equal(await page.getByRole('button',{name:'Share',exact:true}).count(),1)
      const [button,add,cast]=await share.evaluate(el=>[el,el.nextElementSibling,el.nextElementSibling.nextElementSibling]
        .map(node=>node.getBoundingClientRect().toJSON()))
      assert.ok(button.width>=44&&button.height>=44&&button.right<=add.left&&add.right<=cast.left,JSON.stringify({w,h,button,add,cast}))
      assert.ok(Math.abs(button.y-cast.y)<1)
      if(layout===1&&await title.count())assert.ok(await title.evaluate(el=>el.scrollWidth<=el.clientWidth))
    }
    for(const name of ['Home','Search','Stream','Settings']){
      assert.equal(await page.locator('.navbar [aria-label="'+name+'"]').count(),0)
      assert.equal(await page.locator('.top-tabs').getByRole('button',{name,exact:true}).count(),0)
      assert.equal(await page.locator('.bottom-bar').getByRole('button',{name,exact:true}).count(),1)
    }
    const nav=page.locator('.bottom-bar')
    for(const name of ['Home','Search','Stream','Settings']){
      const selected=nav.getByRole('button',{name,exact:true})
      await selected.click()
      await page.waitForFunction(n=>document.querySelector('.bottom-bar [aria-current="page"]')?.ariaLabel===n,name)
      assert.equal(await selected.evaluate(b=>getComputedStyle(b,'::before').backgroundColor),'rgb(88, 215, 163)')
      if(name==='Search'){
        await page.locator('input[aria-label=Search]').waitFor()
        assert.equal(await page.getByRole('button',{name:/^Add (local video|video|to library)$/}).count(),1)
        if(await title.count())assert.ok(await title.evaluate(el=>el.scrollWidth<=el.clientWidth))
      }
      if(name==='Settings'){
        await page.locator('.phone-settings .settings-group').first().waitFor()
        assert.equal(await page.getByRole('dialog').count(),0)
        const panel=page.locator('.phone-settings')
        await panel.evaluate(el=>Promise.all(el.getAnimations().map(a=>a.finished.catch(()=>{}))))
        const r=await panel.boundingBox()
        const bar=await nav.boundingBox()
        assert.ok(Math.abs(r.width-w)<=1&&r.y+r.height<=bar.y+1,JSON.stringify({w,h,r,bar}))
      }
      if(name!=='Search')await shot(page,'mobile-'+name+'-'+w,400)
    }
    await nav.getByRole('button',{name:'Home',exact:true}).click()
    assert.equal(await page.locator('.phone-settings').count(),0)
    await page.locator('.navbar [aria-label^="Add "]').first().click()
    const add=page.getByRole('dialog',{name:'Add to library'})
    await add.waitFor()
    assert.equal(await add.getByText('Stream',{exact:true}).count(),0)
    await page.close()
  }
})

test('Full motion shows one transport glyph at a time on phone, TV and Windows',async t=>{
  for(const [w,h,tv,phone,compat] of [[568,320,false,true,false],[960,540,true,false,true],[1280,720,false,false,false]]){
    const data=sharingHost(tv,phone)
    data.settings.push({name:'Appearance',settings:[{key:'motion',label:'Motion',index:0,values:['Full','Reduced','Off']}]})
    const page=await launch(t,w,h,tv,phone,data,compat)
    await page.emulateMedia({reducedMotion:'no-preference'})
    await patch(page,{video:video()})
    await page.locator('.center-play[aria-label=Pause]').waitFor()
    await patch(page,{video:{...video(),state:'paused'}})
    await page.locator('.center-play.flashing').waitFor({state:'attached'})
    const samples=await page.locator('.center-play.flashing').evaluate(button=>{
      const glyph=button.querySelector(':scope>svg')
      const flash=button.querySelector('.transport-flash')
      const animations=[...glyph.getAnimations(),...flash.getAnimations()]
      return [40,130,200,260,330,410].map(time=>{
        for(const animation of animations){animation.pause();animation.currentTime=time}
        return [Number(getComputedStyle(glyph).opacity),Number(getComputedStyle(flash).opacity)]
      })
    })
    assert.ok(samples[0][1]>.6&&samples.at(-1)[0]>.6,JSON.stringify(samples))
    assert.ok(samples.every(([glyph,flash])=>glyph===0||flash===0),JSON.stringify(samples))
    // Reverse while the previous primary glyph is already fading in. Both
    // animations must start together even though the button stays focused.
    await patch(page,{video:video()})
    const reversal=await page.locator('.center-play.flashing[aria-label=Pause]').evaluate(button=>{
      const main=button.querySelector(':scope>svg'),flash=button.querySelector('.transport-flash')
      for(const animation of flash.getAnimations()){animation.pause();animation.currentTime=60}
      return [Number(getComputedStyle(main).opacity),Number(getComputedStyle(flash).opacity)]
    })
    assert.ok(reversal[0]===0&&reversal[1]>.6,JSON.stringify(reversal))
    await patch(page,{video:{...video(),state:'paused'}})
    await page.locator('.center-play[aria-label=Play]').waitFor()
    await patch(page,{video:{...video(),buffering:true}})
    await page.locator('.buffering-indicator').waitFor()
    assert.equal(await page.locator('.transport-flash,.center-play.flashing').count(),0)
    await patch(page,{video:video()})
    await page.locator('.buffering-indicator').waitFor({state:'detached'})
    assert.equal(await page.locator('.transport-flash,.center-play.flashing').count(),0)
    await page.close()
  }
})

test('Off and Reduced motion never stack a transport flash on the centre button',async t=>{
  for(const [w,h,tv,phone,compat] of [[568,320,false,true,false],[960,540,true,false,true],[1280,720,false,false,false]]){
    const data=sharingHost(tv,phone)
    const motion={key:'motion',label:'Motion',index:1,values:['Full','Reduced','Off']}
    data.settings.push({name:'Appearance',settings:[motion]})
    const page=await launch(t,w,h,tv,phone,data,compat)
    for(const index of [1,2]){
      motion.index=index
      await patch(page,{settings:data.settings,video:video()})
      await page.waitForFunction(mode=>document.documentElement.dataset.motion===mode,motion.values[index])
      await page.locator('.center-play[aria-label=Pause]').waitFor()
      await patch(page,{video:{...video(),state:'paused'}})
      await page.locator('.center-play[aria-label=Play]').waitFor()
      await page.waitForTimeout(80)
      assert.equal(await page.locator('.transport-flash,.center-play.flashing').count(),0)
      assert.equal(await page.locator('.center-play>svg:visible').count(),1)
    }
    await page.close()
  }
})
test('An active stream on an empty device never flashes No video and uses one loader until playback',async t=>{
  for(const [w,h,tv,phone,compat] of [[1280,720,false,false,false],[412,870,false,true,false],[854,393,false,true,true],[960,540,true,false,true],[1280,720,true,false,false]]){
    const data=sharingHost(tv,phone)
    data.library={items:[],rows:[],shelves:[]}
    data.settings[0].settings.push({key:'accent',label:'Accent colour',index:1,values:['Red','#58D7A3']})
    const page=await launch(t,w,h,tv,phone,data,compat)
    const status={...video(),id:721,torrent:true,state:'loading',time:0}
    await patch(page,{video:status})
    const loader=page.locator('.playback-loader:visible')
    await loader.waitFor()
    const checkLoader=async()=>{
      assert.equal(await loader.count(),1)
      const geometry=await loader.evaluate(el=>{
        const r=el.parentElement.getBoundingClientRect(),s=getComputedStyle(el)
        return {cx:r.x+r.width/2,cy:r.y+r.height/2,diameter:r.width,height:r.height,
          ink:getComputedStyle(el.querySelector('stop')).stopColor,loop:s.animationIterationCount,timing:s.animationTimingFunction,
          duration:s.animationDuration,arc:el.querySelector('path').getTotalLength(),tail:getComputedStyle(el.querySelector('stop:last-child')).stopOpacity}
      })
      assert.ok(Math.abs(geometry.cx-w/2)<1&&Math.abs(geometry.cy-h/2)<1,JSON.stringify(geometry))
      assert.ok(Math.abs(geometry.diameter-Math.min(46,.12*Math.min(w,h)))<1&&Math.abs(geometry.diameter-geometry.height)<1)
      assert.ok(Math.abs(geometry.arc-22.25*Math.PI)<.1)
      assert.equal(geometry.tail,'0')
      assert.equal(geometry.ink,'rgb(88, 215, 163)')
      assert.equal(geometry.duration,'1.1s')
      assert.equal(geometry.loop,'infinite')
      assert.equal(geometry.timing,'linear')
    }
    await checkLoader()
    const phase=()=>loader.evaluate(el=>getComputedStyle(el).transform)
    const first=await phase()
    await page.waitForTimeout(170)
    assert.notEqual(await phase(),first)
    await patch(page,{video:{...status,openingMessage:'Finding peers…'}})
    await page.getByText('Finding peers…').waitFor()
    await checkLoader()
    const message=await page.locator('.stream-stage span').boundingBox()
    assert.ok(message.y>h/2+19 && message.y+message.height<h)
    assert.equal(await page.getByText('No video',{exact:true}).isVisible(),false)
    await shot(page,'loading-'+(tv?'tv-':phone?'mobile-':'desktop-')+w,290)
    await patch(page,{video:{...status,state:'playing'}})
    await page.locator('.center-play').waitFor()
    await patch(page,{video:{...status,time:3500,state:'playing',buffering:true}})
    await page.locator('.buffering-indicator').waitFor()
    await checkLoader()
    assert.equal(await page.locator('.center-play svg:visible,.transport-flash:visible').count(),0)
    await page.emulateMedia({reducedMotion:'reduce'})
    await page.waitForFunction(()=>getComputedStyle(document.querySelector('.playback-loader')).animationName==='none')
    await patch(page,{video:{...status,time:3500,state:'paused',buffering:true}})
    await loader.waitFor({state:'detached'})
    await page.locator('.center-play>svg:visible').waitFor()
    await page.close()
  }
})

test('Audio Cast receiver animates during playback and changes its own audio preferences',async t=>{
  for(const [width,height,tv,phone] of screenSizes){
    const group=tv?'tv':phone?'phone':'desktop'
    const page=await launch(t,phone?812:width,phone?375:height,tv,phone,sharingHost(tv,phone))
    const shared={...video(),id:2147483647,sharedTitle:'The Rain',localServer:true,mediaId:1,audioOnly:true,
      info:[['Audio source','AAC · stereo'],['Audio sample rate','48 kHz'],['Audio bitrate','192 kbps']]}
    await patch(page,{server:{role:'guest',items:[{id:1,title:'The Rain',folder:'Cast',castAt:4000,audioOnly:true}]},video:shared})
    const player=page.locator('.player.is-audio')
    const canvas=player.locator('canvas').first()
    await canvas.waitFor()
    const picture=()=>canvas.evaluate(c=>c.toDataURL())
    const first=await picture()
    await page.waitForTimeout(220)
    assert.notEqual((await picture())===first,true)
    await shot(page,'audio-receiver-'+group,340)
    assert.equal(await player.locator('[aria-label="Brightness boost"]').count(),0)
    await player.getByRole('button',{name:'Picture-in-picture'}).click()
    assert.deepEqual(await sent(page,'pip'),[{action:'pip',id:shared.id,mediaId:1}])
    await player.getByRole('button',{name:'Audio quality',exact:true}).click()
    const quality=page.getByRole('dialog',{name:'Audio quality'})
    assert.equal(await quality.getByText('48 kHz').isVisible(),false)
    assert.equal(await quality.locator('[data-setting="eq"]').isVisible(),false)
    assert.equal(await quality.locator('[data-setting="restore"]').isVisible(),true)
    assert.deepEqual(await quality.locator('[data-setting]:visible').evaluateAll(rows=>rows.map(r=>r.dataset.setting)),
      [tv?'tvSound':phone?'channels':'output','restore'])
    await shot(page,'audio-quality-'+group,380)
    await quality.getByRole('button',{name:'More options'}).click()
    await quality.getByText('48 kHz').waitFor()
    await quality.locator('[data-setting="eq"]').waitFor()
    await quality.getByRole('button',{name:'Fewer options'}).click()
    const visual=player.locator('.listening')
    assert.equal(await visual.getAttribute('data-visual'),'Bloom')
    for(const [index,style] of [[1,'Silk'],[2,'Orbit'],[3,'Still'],[0,'Bloom']]){
      await quality.getByRole('button',{name:style,exact:true}).click()
      await player.locator('.listening[data-visual="'+style+'"]').waitFor()
      const command=(await sent(page,'setting')).at(-1)
      assert.equal(command.key,'audioVisual')
      assert.equal(command.index,index)
      await page.keyboard.press('Escape')
      await quality.waitFor({state:'hidden'})
      await shot(page,'audio-'+style.toLowerCase()+'-'+group,460)
      const start=await picture()
      await page.waitForTimeout(170)
      assert.equal((await picture())===start,style==='Still')
      await player.getByRole('button',{name:'Audio quality',exact:true}).click()
    }
    await quality.locator('[data-setting="restore"]').click()
    await quality.getByRole('button',{name:'Dialogue',exact:true}).click()
    assert.equal((await sent(page,'setting')).at(-1).key,'restore')
    assert.equal((await sent(page,'setting')).at(-1).index,1)
    assert.equal((await sent(page,'serverControl')).length,0)
    await page.keyboard.press('Escape')
    await patch(page,{video:{...shared,state:'paused'}})
    await page.waitForTimeout(180)
    const paused=await picture()
    await page.waitForTimeout(170)
    assert.ok((await picture())===paused)
    await page.emulateMedia({reducedMotion:'reduce'})
    await patch(page,{video:shared})
    await page.waitForTimeout(120)
    const reduced=await picture()
    await page.waitForTimeout(160)
    assert.ok((await picture())===reduced)
    await page.emulateMedia({reducedMotion:'no-preference'})
    await page.waitForTimeout(220)
    assert.ok((await picture())!==reduced)
    await page.close()
  }
})

test('Orange offline covers keep a centred black mark, a real title and a stream-only badge',async t=>{
  for(const [w,h,tv,phone] of [...screenSizes,[320,700,false,true],[412,915,false,true],[768,1024,false,true]]){
    const group=tv?'tv':phone?'phone-'+w:'desktop'
    const state=sharingHost(tv,phone)
    const page=await launch(t,w,h,tv,phone,state)
    await page.route('**/art/*/*',route=>route.fulfill({status:404,body:''}))
    const films=['The Court','Winter Sun','A Very Long Local Movie Name','Two Rivers','Red Hills'].map((title,i)=>({
      ...items[1],title,id:71+i,stream:i===0,streamed:i===0,position:i===0?23000:0}))
    const rows=films.map((_,i)=>({current:i,entries:[i]}))
    await patch(page,{library:{items:films,rows,shelves:[{title:'Continue Watching',rows:[0]},{title:'Stream',rows:[0]},{title:'Local',rows:[1,2,3,4]}]}})
    const row=page.locator('[data-rail="Stream"]')
    const card=row.locator('.poster-surface').first()
    await card.scrollIntoViewIfNeeded()
    await card.locator('.missing-cover').waitFor()
    await page.waitForTimeout(400)
    const mark=await card.locator('.cover-mark').boundingBox(),box=await card.boundingBox()
    approximate(mark.x+mark.width/2,box.x+box.width/2)
    approximate(mark.y+mark.height/2,box.y+box.height*.465)
    approximate(mark.width,box.width*.41)
    const text=await card.locator('strong').boundingBox(),badge=await card.locator('.stream-mark').boundingBox()
    assert.ok(mark.y>badge.y+badge.height&&mark.y+mark.height<text.y&&text.y+text.height<box.y+box.height)
    assert.equal(await card.locator('strong').textContent(),'The Court')
    assert.equal(await page.locator('[data-rail="Local"] .stream-mark').count(),0)
    assert.equal(await card.locator('.missing-cover').evaluate(el=>getComputedStyle(el).backgroundColor),'rgb(255, 121, 0)')
    if(phone){
      approximate(box.width,w*(w>=600?.25:.33))
      assert.ok(await card.evaluate(el=>parseFloat(getComputedStyle(el).borderTopLeftRadius)>=13))
    }
    await shot(page,'offline-cover-'+group,140)
    if(evidence)await card.screenshot({path:join(evidence,'card-'+group+'.png')})
    await page.close()
  }
})

test('A corrupt IMDb poster evicts only the broken blob and retries the approved title',async t=>{
  const initial=host(false,false)
  const page=await launch(t,1280,720,false,false,initial)
  await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'online',index:1})))
  await page.getByRole('button',{name:'Movies',exact:true}).first().click()
  let requests=0
  await page.route('**/matched/4/poster',route=>++requests===1
    ?route.fulfill({contentType:'image/jpeg',body:Buffer.from('invalid JPEG')})
    :route.fallback())
  await patch(page,{posterMatch:{id:4,imdb:'tt1234567'}})
  const poster=page.locator('.grid [data-poster="4"] .matched-art')
  await poster.waitFor({state:'attached'})
  await page.waitForFunction(()=>document.querySelector('.grid [data-poster="4"] .matched-art')?.naturalWidth>0)
  assert.equal(requests,2)
  await page.locator('.grid [data-poster="4"] .poster-fallback').waitFor({state:'hidden'})
})

test('Windows Home Share matches the markup and Local Share opens without starting a server',async t=>{
  const page=await launch(t,1280,720,false,false,sharingHost(false,false))
  await page.locator('.navbar').getByRole('button',{name:'Share',exact:true}).click()
  const share=page.getByRole('dialog',{name:'Share'})
  const local=share.getByRole('button',{name:'Local Share',exact:true})
  const group=share.getByRole('button',{name:'Watch Party',exact:true})
  await local.waitFor()
  await share.evaluate(node=>Promise.all(node.getAnimations().map(a=>a.finished.catch(()=>{}))))
  await shot(page,'windows-home-share-aligned',380)
  const find=share.getByRole('button',{name:'Find a server',exact:true})
  const [box,a,b,c]=await Promise.all([share.boundingBox(),local.boundingBox(),find.boundingBox(),group.boundingBox()])
  assert.ok(box.width>=415&&box.width<=431&&box.height>=355&&box.height<=390,JSON.stringify(box))
  for(const row of [b,c])assert.ok(Math.abs(a.width-row.width)<1&&Math.abs(a.height-row.height)<1&&Math.abs(a.x-row.x)<1)
  assert.ok(a.y<b.y&&b.y<c.y)
  await local.click()
  const next=page.getByRole('dialog',{name:'Local Server'})
  await next.getByRole('button',{name:/Share a movie/}).waitFor()
  await next.getByRole('button',{name:/Share a folder/}).waitFor()
  await shot(page,'windows-home-local-share-preview',380)
  for(const action of ['serverStart','serverScan','serverPick','serverShareTitle','host'])assert.deepEqual(await sent(page,action),[])
})

async function openTitleOptions(page){
  const header=page.locator('.detail-head')
  const more=header.getByRole('button',{name:'More options',exact:true})
  if(await more.isVisible()){await more.click();return}
  await header.getByRole('button',{name:'Settings',exact:true}).click()
  await page.getByRole('button',{name:'Title options',exact:true}).click()
}
test('Local Share previews a movie and reviews exactly the selected series episodes',async t=>{
  const page=await launch(t,1280,800,false,false,sharingHost(false,false))
  const open=async id=>{
    await page.locator('[data-rail="Continue Watching"] [data-poster="'+id+'"] .poster-face').click()
    await page.locator('.detail [aria-label="Share"]').click()
  }
  const local=page.getByRole('dialog',{name:'Local Server'})
  await open(4)
  await page.getByRole('button',{name:'Share movie',exact:true}).click()
  await patch(page,{server:{role:'off',folders:[{id:1,count:1,name:'Selected file'}],
    items:[{...serverItems[0],id:1,reviewId:91,title:'Detour'}]}})
  const movie=local.locator('.single-review')
  await movie.locator('.share-progress b').getByText('24:27',{exact:true}).waitFor()
  assert.equal(await movie.getByText('Only this file').count(),0)
  assert.equal(await movie.getByText('Paired devices can read this entire file.').count(),1)
  const movieControls=await movie.locator('.share-confirm-actions').evaluate(el=>{
    const [left,right]=el.querySelectorAll('button')
    return {gap:right.offsetLeft-left.offsetLeft-left.offsetWidth,widthDifference:Math.abs(left.offsetWidth-right.offsetWidth)}
  })
  assert.ok(Math.abs(movieControls.gap-12)<=1&&movieControls.widthDifference<=1,JSON.stringify(movieControls))
  await shot(page,'local-share-movie-approved',260)
  await movie.getByRole('button',{name:'Cancel',exact:true}).click()
  assert.deepEqual(await sent(page,'serverStart'),[])
  await patch(page,{server:{role:'off'}})
  await page.keyboard.press('Escape')
  await open(1)
  const share=page.getByRole('dialog',{name:'Share',exact:true})
  await share.getByText('8 ep',{exact:true}).waitFor()
  await shot(page,'local-share-series-approved',250)
  await share.getByRole('button',{name:'Share series',exact:true}).click()
  await local.getByRole('button',{name:'Season 2',exact:true}).waitFor()
  assert.equal(await local.locator('.share-progress').count(),0)
  await local.getByRole('button',{name:'Select all',exact:true}).click()
  await local.getByText('8 selected',{exact:true}).waitFor()
  await local.getByRole('button',{name:'Select all',exact:true}).click()
  await local.getByRole('button',{name:'Select S1 E1',exact:true}).click()
  await local.getByRole('button',{name:'Season 2',exact:true}).click()
  await local.getByRole('button',{name:'Select S2 E1',exact:true}).click()
  await local.getByText('2 selected',{exact:true}).waitFor()
  await shot(page,'local-share-episode-picker-approved',260)
  await local.getByRole('button',{name:'Continue',exact:true}).click()
  assert.deepEqual(await sent(page,'serverShareEpisodes'),[{action:'serverShareEpisodes',ids:[1,17]}])
  assert.deepEqual(await sent(page,'serverStartEpisodes'),[])
  await patch(page,{server:{role:'off',episodeReview:true,folders:[{id:2,count:2,name:'Selected episodes'}],
    items:[{...serverItems[0],id:1,reviewId:101,title:'Last Tide - S01 E01'},
      {...serverItems[0],id:2,reviewId:102,title:'Last Tide - S02 E01'}]}})
  await local.getByText('2 episodes selected. Paired devices can read these entire files.').waitFor()
  await shot(page,'local-share-episode-review-approved',260)
  await local.getByRole('button',{name:'Start sharing',exact:true}).click()
  assert.deepEqual(await sent(page,'serverStartEpisodes'),[{action:'serverStartEpisodes',reviewIds:[101,102]}])
  assert.deepEqual(await sent(page,'serverStart'),[])
})

test('Find a server routes Local Share and Watch Party independently',async t=>{
  for(const chooseParty of [false,true]){
    const page=await launch(t,1440,900,false,false,sharingHost(false,false))
    await page.locator('.navbar').getByRole('button',{name:'Share',exact:true}).click()
    await page.getByRole('button',{name:'Find a server',exact:true}).click()
    const dialog=page.getByRole('dialog',{name:'Find a server'})
    await dialog.getByRole('heading',{name:'Nearby servers',exact:true}).waitFor()
    assert.deepEqual(await sent(page,'serverScan'),[{action:'serverScan'}])
    assert.deepEqual(await sent(page,'discover'),[])
    await patch(page,{server:{role:'off',scanning:true,rooms:[]}})
    assert.deepEqual(await sent(page,'discover'),[])
    await patch(page,{server:{role:'off',rooms:['ABC123']}})
    await page.waitForFunction(()=>window.commands.some(c=>c.action==='discover'))
    await patch(page,{nearby:{scanning:true,rooms:[]}})
    await patch(page,{nearby:{rooms:['ABC123']}})
    const local=dialog.getByRole('button',{name:/ABC123.*Local Share/})
    const group=dialog.getByRole('button',{name:/ABC123.*Watch Party/})
    await group.waitFor()
    const row=chooseParty?group:local
    await row.click()
    assert.equal(await row.locator('.server-select-dot').count(),1)
    assert.equal(await (chooseParty?local:group).locator('.server-select-dot').count(),0)
    for(const badge of await dialog.locator('.nearby-service-badge').all()){
      const contrast=await badge.evaluate(el=>{
        const style=getComputedStyle(el)
        const luma=color=>color.match(/\d+/g).slice(0,3).map(v=>Number(v)/255)
          .map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4)
          .reduce((total,v,i)=>total+v*[.2126,.7152,.0722][i],0)
        const bright=luma(style.color),dark=luma(style.backgroundColor)
        return (Math.max(bright,dark)+.05)/(Math.min(bright,dark)+.05)
      })
      assert.ok(contrast>=7,'service badge contrast '+contrast)
    }
    await shot(page,'find-a-server-real-labels-'+(chooseParty?'watch-party':'local-share'),320)
    const field=dialog.getByRole('textbox',{name:chooseParty?'Pairing code':'Server code'})
    await field.fill('0000 1234')
    await dialog.getByRole('button',{name:chooseParty?'Join':'Connect',exact:true}).click()
    const action=chooseParty?'join':'serverJoin'
    assert.deepEqual(await sent(page,action),[{action,room:'ABC123',code:'00001234'}])
    assert.deepEqual(await sent(page,chooseParty?'serverJoin':'join'),[])
    assert.deepEqual(await sent(page,'serverStart'),[])
    await page.close()
  }
})
test('Home Cast opens a separate series screen, then previews one episode before sending',async t=>{
  for(const [tv,phone,width,height] of [[false,false,1440,900],[true,false,1280,720]]){
    const page=await launch(t,width,height,tv,phone,sharingHost(tv,phone))
    await page.locator('.navbar [aria-label="Cast"]').click()
    await page.getByRole('button',{name:'Cast a title',exact:true}).click()
    const library=page.getByRole('dialog',{name:'Cast',exact:true})
    const first=library.locator('.cast-library-card').first()
    assert.equal(await first.locator('.cast-library-label strong').textContent(),'Last Tide')
    assert.equal(await first.locator('.cast-library-label small').count(),0)
    assert.equal(await library.getByRole('button',{name:'Night Train',exact:true}).locator('.cast-library-label small').textContent(),'24:27')
    await library.getByRole('button',{name:'Last Tide',exact:true}).click()
    const episodes=page.getByRole('dialog',{name:'Last Tide',exact:true})
    await episodes.getByRole('heading',{name:'Last Tide',exact:true}).waitFor()
    assert.equal(await episodes.locator('.cast-library-card').count(),0)
    assert.equal(await episodes.getByRole('textbox',{name:'Search your library'}).count(),0)
    assert.equal(await episodes.getByRole('button',{name:'Continue',exact:true}).isDisabled(),true)
    const group=episodes.getByRole('group',{name:'Choose one episode'})
    await group.getByRole('button',{name:/^Episode 2,/}).click()
    assert.equal(await episodes.getByRole('button',{name:'Continue',exact:true}).isEnabled(),true)
    await episodes.getByRole('button',{name:'Season 2',exact:true}).click()
    assert.equal(await group.locator('[aria-pressed=true]').count(),0)
    assert.equal(await episodes.getByRole('button',{name:'Continue',exact:true}).isDisabled(),true)
    await group.getByRole('button',{name:/^Episode 1,/}).click()
    await group.getByRole('button',{name:/^Episode 2,/}).click()
    assert.equal(await group.locator('[aria-pressed=true]').count(),1)
    await episodes.getByRole('button',{name:'Continue',exact:true}).click()
    await library.getByRole('group',{name:'Cast method'}).waitFor()
    await library.getByText('Season 2 · Episode 2',{exact:true}).waitFor()
    assert.equal(await library.locator('.cast-episode-timeline b').textContent(),'24:27')
    assert.deepEqual(await sent(page,'serverCastTitle'),[])
    if(tv)await page.evaluate(()=>window.playerEvent({back:true}))
    else await library.getByRole('button',{name:'Back',exact:true}).click()
    await episodes.getByRole('heading',{name:'Last Tide',exact:true}).waitFor()
    assert.equal(await episodes.getByRole('button',{name:/^Episode 2,/}).getAttribute('aria-pressed'),'true')
    await episodes.getByRole('button',{name:'Continue',exact:true}).click()
    await library.getByRole('button',{name:'Start casting',exact:true}).click()
    assert.deepEqual(await sent(page,'serverCastTitle'),[])
    await library.getByRole('button',{name:'Video & Audio',exact:true}).click()
    assert.deepEqual(await sent(page,'serverCastTitle'),[{action:'serverCastTitle',id:18}])
    assert.deepEqual(await sent(page,'screenCast'),[])
    await page.close()
  }
})

test('Finder preserves the selected service on failed PIN and returns to Finder on disconnect',async t=>{
  for(const tv of [false,true]){
    const page=await launch(t,tv?960:1440,tv?540:900,tv,false,sharingHost(tv,false))
    await page.locator('.navbar').getByRole('button',{name:'Share',exact:true}).click()
    await page.getByRole('button',{name:'Find a server',exact:true}).click()
    const finder=page.getByRole('dialog',{name:'Find a server'})
    await finder.getByRole('heading',{name:'Nearby servers'}).waitFor()
    await patch(page,{server:{role:'off',scanning:true,rooms:[]}})
    await patch(page,{server:{role:'off',rooms:['ABC123']}})
    await page.waitForFunction(()=>window.commands.some(c=>c.action==='discover'))
    await patch(page,{nearby:{rooms:['ABC123']}})
    const local=finder.getByRole('button',{name:/ABC123.*Local Share/})
    const party=finder.getByRole('button',{name:/ABC123.*Watch Party/})
    await party.waitFor()
    await local.click()
    const code=finder.getByRole('textbox',{name:'Server code'})
    const connect=finder.getByRole('button',{name:'Connect',exact:true})
    await code.fill('0000 0000')
    await connect.click()
    await patch(page,{server:{role:'off',connecting:true,rooms:['ABC123']}})
    await finder.getByRole('button',{name:'Cancel',exact:true}).waitFor()
    await patch(page,{server:{role:'off',rooms:['ABC123'],message:'Could not join. Check the server and request a new code.'}})
    await finder.getByRole('alert').filter({hasText:'Could not join.'}).waitFor()
    assert.equal(await local.getAttribute('aria-pressed'),'true')
    assert.equal((await sent(page,'serverScan')).length,1)
    assert.deepEqual(await sent(page,'serverPlay'),[])
    await code.fill('0123 4567')
    await connect.click()
    await patch(page,{server:{role:'off',connecting:true,rooms:['ABC123']}})
    await finder.getByRole('button',{name:'Cancel',exact:true}).click()
    assert.equal((await sent(page,'serverLeave')).length,1)
    await patch(page,{server:{role:'off',rooms:[]}})
    await party.waitFor()
    assert.equal(await party.getAttribute('aria-pressed'),'false')
    assert.equal(await finder.getByRole('button',{name:'Join',exact:true}).count(),0)
    assert.deepEqual(await sent(page,'join'),[])
    await patch(page,{server:{role:'guest',room:'ABC123',items:serverItems}})
    await finder.getByRole('button',{name:'Disconnect',exact:true}).click()
    await patch(page,{server:{role:'off',rooms:[]}})
    await finder.getByRole('heading',{name:'Nearby servers'}).waitFor()
    assert.equal(await finder.getByRole('button',{name:/Share a movie/}).count(),0)
    assert.equal((await sent(page,'serverLeave')).length,2)
    await page.close()
  }
})
test('Home Local Share uses landscape library artwork and directly opens safe episode review',async t=>{
  for(const [tv,width,height] of [[false,1440,900],[true,1280,720]]){
    const platform=tv?'android-tv':'windows'
    const page=await launch(t,width,height,tv,false,sharingHost(tv,false))
    await page.locator('.navbar').getByRole('button',{name:'Share',exact:true}).click()
    await page.getByRole('button',{name:'Local Share',exact:true}).click()
    const local=page.getByRole('dialog',{name:'Local Server',exact:true})
    await local.getByRole('button',{name:/Share a movie/}).click()
    const cards=local.locator('[data-share-item]')
    const search=local.getByRole('textbox',{name:'Search your library'})
    const browse=local.getByRole('button',{name:'Browse files',exact:true})
    const movie=local.getByRole('button',{name:'Detour',exact:true})
    const series=local.getByRole('button',{name:'Last Tide',exact:true})
    await series.locator('img.loaded').waitFor()
    await shot(page,'local-share-library-'+platform,250)
    const geometry=await local.locator('.share-library').evaluate(root=>{
      const box=el=>{const r=el.getBoundingClientRect();return {x:r.x,y:r.y,right:r.right,bottom:r.bottom,width:r.width,height:r.height}}
      const [first,second]=root.querySelectorAll('[data-share-item]')
      return {first:box(first),second:box(second),search:box(root.querySelector('input')),
        browse:box(root.querySelector('.share-search-row button')),label:box(first.querySelector('.cast-library-label'))}
    })
    assert.ok(Math.abs(geometry.first.width-476)<3,JSON.stringify(geometry))
    assert.ok(Math.abs(geometry.first.width/geometry.first.height-2.34)<.03,JSON.stringify(geometry))
    assert.ok(Math.abs(geometry.first.x-geometry.second.x)<1&&geometry.second.y>=geometry.first.bottom+15,JSON.stringify(geometry))
    assert.ok(Math.abs(geometry.search.x-geometry.first.x)<1&&Math.abs(geometry.browse.right-geometry.first.right)<1
      &&Math.abs(geometry.search.y-geometry.browse.y)<1,JSON.stringify(geometry))
    assert.ok(Math.abs(geometry.label.bottom-geometry.first.bottom)<=2,JSON.stringify(geometry))
    assert.equal(await movie.locator('small').textContent(),'24:27')
    assert.equal(await series.locator('small').count(),0)
    await browse.click()
    assert.deepEqual(await sent(page,'serverPickFile'),[{action:'serverPickFile'}])
    assert.deepEqual(await sent(page,'serverStart'),[])
    await search.fill('Tide')
    assert.equal(await cards.count(),1)
    await series.click()
    const picker=local.locator('.series-review')
    await picker.getByText('Last Tide',{exact:true}).waitFor()
    assert.equal(await cards.count(),0)
    assert.equal(await search.count(),0)
    assert.deepEqual(await sent(page,'serverShareTitle'),[])
    assert.deepEqual(await sent(page,'serverShareEpisodes'),[])
    const ep=picker.getByRole('button',{name:'Select S1 E1',exact:true})
    const next=picker.getByRole('button',{name:'Select S1 E2',exact:true})
    assert.equal(await ep.locator('small').textContent(),'24:27')
    const [a,b]=await Promise.all([ep.boundingBox(),next.boundingBox()])
    assert.ok(a&&b&&Math.abs(a.y-b.y)<1&&b.x>a.x+a.width,JSON.stringify({a,b}))
    await picker.getByRole('button',{name:'Select all',exact:true}).click()
    await picker.getByText('8 selected',{exact:true}).waitFor()
    await shot(page,'local-share-series-picker-'+platform,250)
    if(tv)await page.evaluate(()=>window.playerEvent({back:true}))
    else await local.getByRole('button',{name:'Back',exact:true}).click()
    await series.waitFor()
    assert.equal(await search.inputValue(),'Tide')
    await series.click()
    await picker.getByText('0 selected',{exact:true}).waitFor()
    await ep.click()
    await picker.getByRole('button',{name:'Season 2',exact:true}).click()
    await picker.getByRole('button',{name:'Select S2 E1',exact:true}).click()
    await picker.getByRole('button',{name:'Continue',exact:true}).click()
    assert.deepEqual(await sent(page,'serverShareEpisodes'),[{action:'serverShareEpisodes',ids:[1,17]}])
    assert.deepEqual(await sent(page,'serverStartEpisodes'),[])
    await patch(page,{server:{role:'off',episodeReview:true,folders:[{id:2,count:2,name:'Selected episodes'}],
      items:[{...serverItems[0],id:1,reviewId:101},{...serverItems[0],id:2,reviewId:102}]}})
    await picker.getByText('2 episodes selected. Paired devices can read these entire files.').waitFor()
    await shot(page,'local-share-series-review-'+platform,250)
    await picker.getByRole('button',{name:'Cancel',exact:true}).click()
    assert.deepEqual(await sent(page,'serverClear'),[{action:'serverClear'}])
    await patch(page,{server:{role:'off'}})
    await series.waitFor()
    assert.deepEqual(await sent(page,'serverStartEpisodes'),[])
    assert.deepEqual(await sent(page,'serverStart'),[])
    await page.close()
  }
})

test('Share and Cast count only distinct downloaded episodes and preserve sparse numbering',async t=>{
  const show='Sparse Fixture'
  const make=(id,season,episode,extra={})=>({...items[0],id,title:show,season,episode,...extra})
  const videos=[
    make(81,1,8),make(22,1,2,{stream:true,streamed:true}),make(71,1,7),make(31,1,3),
    make(13,1,1),make(60,1,6,{stream:true}),make(41,1,4),make(51,1,5),
    make(90,1,3),make(101,3,1,{title:'Other seasons'}),make(100,1,1,{title:'Other seasons'}),
    make(0,1,2),make(2147483647,1,6),make(17,1,2,{audioOnly:true})
  ]
  const rows=[
    {current:4,entries:[0,8,5,6,4,3,1,12,7,13,2,11,4,25]},
    {current:9,entries:[9,10]},
    // Native hosts normally put streams in a separate series row.
    {current:1,entries:[5,1]}
  ]
  const library={items:videos,rows,shelves:[{title:'Recently Added',rows:[0,1]}]}
  const page=await launch(t,1440,900,false,false,{...sharingHost(false,false),library})
  for(const share of [true,false]){
    const surface=share?'Share':'Cast'
    await page.locator('.navbar').getByRole('button',{name:surface,exact:true}).click()
    if(share){
      await page.getByRole('button',{name:'Local Share',exact:true}).click()
      await page.getByRole('button',{name:/Share a movie/}).click()
    }else await page.getByRole('button',{name:'Cast a title',exact:true}).click()
    const panel=page.getByRole('dialog',{name:share?'Local Server':'Cast',exact:true})
    const title=panel.getByRole('button',{name:show,exact:true})
    assert.equal(await title.count(),1)
    assert.equal(await title.locator('small').count(),0)
    const tile=(share?'data-share-item':'data-cast-item')
    assert.equal(await page.locator('['+tile+'="22"]').count(),share?0:1)
    if(!share)assert.equal(await page.locator('[data-cast-item="22"] small').textContent(),'24:27')
    await shot(page,'sparse-library-'+surface.toLowerCase(),250)
    await title.click()
    const chips=page.locator(share?'.share-episode-list button strong':'.cast-episode-chips button strong')
    assert.deepEqual(await chips.allTextContents(),[1,3,4,5,7,8].map(n=>'Episode '+n))
    assert.equal(await page.getByRole('button',{name:'Season 1',exact:true}).count(),1)
    await shot(page,'sparse-picker-'+surface.toLowerCase(),250)
    if(share){
      await page.getByRole('button',{name:'Select all',exact:true}).click()
      await page.getByRole('button',{name:'Continue',exact:true}).click()
      assert.deepEqual(await sent(page,'serverShareEpisodes'),[{action:'serverShareEpisodes',ids:[13,31,41,51,71,81]}])
      assert.deepEqual(await sent(page,'serverStartEpisodes'),[])
    }else{
      await page.getByRole('button',{name:/^Episode 7,/}).click()
      await page.getByRole('button',{name:'Continue',exact:true}).click()
      await page.getByText('Season 1 · Episode 7',{exact:true}).waitFor()
      assert.deepEqual(await sent(page,'serverCastTitle'),[])
    }
    await page.keyboard.press('Escape')
  }
  // Seasons from the native row are also ordered by their original number.
  await page.locator('.navbar').getByRole('button',{name:'Cast',exact:true}).click()
  await page.getByRole('button',{name:'Cast a title',exact:true}).click()
  await page.getByRole('dialog',{name:'Cast',exact:true}).getByRole('button',{name:'Other seasons',exact:true}).click()
  const seasons=page.locator('.cast-episode-picker .seasons button')
  assert.equal(await seasons.count(),2)
  assert.equal(await seasons.nth(0).getAttribute('aria-description'),'1 episode')
  await page.getByRole('button',{name:'Season 1',exact:true}).waitFor()
  await page.getByRole('button',{name:'Season 3',exact:true}).waitFor()
})

test('Share and Cast distinguish the visible season count from the downloaded series total',async t=>{
  for(const total of [8,5]){
    const data=sharingHost(false,false)
    if(total===5) data.library={...data.library,items:data.library.items.map(v=>v.title==='Last Tide'&&v.season===2?{...v,stream:true}:v)}
    const page=await launch(t,1440,900,false,false,data)
    for(const share of [true,false]){
      const surface=share?'Share':'Cast'
      await page.locator('.navbar').getByRole('button',{name:surface,exact:true}).click()
      if(share){
        await page.getByRole('button',{name:'Local Share',exact:true}).click()
        await page.getByRole('button',{name:/Share a movie/}).click()
      }else await page.getByRole('button',{name:'Cast a title',exact:true}).click()
      const panel=page.getByRole('dialog',{name:share?'Local Server':'Cast',exact:true})
      const card=panel.getByRole('button',{name:'Last Tide',exact:true})
      assert.equal(await card.locator('small').count(),0)
      await card.click()
      const picker=page.locator(share?'.series-review':'.cast-episode-picker')
      const chips=picker.locator(share?'.share-episode-list button strong':'.cast-episode-chips button strong')
      const kicker=picker.locator('.local-episode-availability')
      const tab1=picker.getByRole('button',{name:'Season 1',exact:true})
      const tab2=picker.getByRole('button',{name:'Season 2',exact:true})
      assert.equal(await tab1.getAttribute('aria-description'),'5 episodes')
      assert.equal(await tab1.locator('.season-episode-count').textContent(),'5')
      assert.doesNotMatch(await tab1.textContent(),/·/)
      assert.equal(await kicker.textContent(),total===8?'5 of 8 episodes':'5 episodes')
      assert.equal(await picker.locator('[aria-pressed=true]').count(),1)
      assert.deepEqual(await chips.allTextContents(),[1,2,3,4,5].map(i=>'Episode '+i))
      assert.equal(await picker.locator(share?'.share-episode-badge':'.cast-series-poster b').textContent(),total+(share?' ep':' episodes'))
      await shot(page,'episode-availability-'+surface.toLowerCase()+'-'+total+'-season-1',140)
      if(total===8){
        assert.equal(await tab2.locator('.season-episode-count').textContent(),'3')
        assert.doesNotMatch(await tab2.textContent(),/·/)
        await tab2.click()
        assert.equal(await kicker.textContent(),'3 of 8 episodes')
        assert.deepEqual(await chips.allTextContents(),[1,2,3].map(i=>'Episode '+i))
        await shot(page,'episode-availability-'+surface.toLowerCase()+'-'+total+'-season-2',140)
      }else assert.equal(await tab2.count(),0)
      assert.deepEqual(await sent(page,'serverShareEpisodes'),[])
      assert.deepEqual(await sent(page,'serverCastTitle'),[])
      await page.keyboard.press('Escape')
    }
    await page.close()
  }
})

test('Local Share keeps Continue and Cancel visible at 720p and compact TV; only extra episodes scroll',async t=>{
  for(const [width,height,tv,fromDetails,extra] of [
    [1280,720,false,false,0],[960,540,true,false,0],
    [1280,720,false,true,0],[960,540,true,true,0],
    [1280,720,false,false,13],[960,540,true,true,13]
  ]){
    const data=sharingHost(tv,false)
    const videos=data.library.items.map(v=>v.title==='Last Tide'&&v.season===1?{...v,duration:(20+v.episode)*60000}:v)
    const series=data.library.rows[0]
    const additions=Array.from({length:extra},(_,i)=>({...videos[0],id:101+i,episode:6+i,duration:(26+i)*60000}))
    data.library={...data.library,items:[...videos,...additions],rows:[{...series,entries:[...series.entries,...additions.map((_,i)=>videos.length+i)]},...data.library.rows.slice(1)]}
    const page=await launch(t,width,height,tv,false,data)
    const key=(tv?'tv':'windows')+'-'+(fromDetails?'details':'home')+'-'+(extra?'long':'short')
    const open=()=>{
      if(fromDetails)return page.locator('[data-rail="Continue Watching"] [data-poster="1"] .poster-face').first().click()
      return page.locator('.navbar').getByRole('button',{name:'Share',exact:true}).click()
    }
    await open()
    if(fromDetails){
      await page.locator('.detail [aria-label="Share"]').click()
      await page.getByRole('button',{name:'Share series',exact:true}).click()
    }else{
      await page.getByRole('button',{name:'Local Share',exact:true}).click()
      await page.getByRole('button',{name:/Share a movie/}).click()
      await page.getByRole('dialog',{name:'Local Server',exact:true}).getByRole('button',{name:'Last Tide',exact:true}).click()
    }
    const picker=page.locator('.series-review[data-selecting=true]')
    const go=picker.getByRole('button',{name:'Continue',exact:true})
    await go.waitFor()
    assert.equal(await go.isDisabled(),true)
    const list=picker.locator('.share-episode-list')
    assert.deepEqual((await list.locator('button small').allTextContents()).slice(0,5),['21:00','22:00','23:00','24:00','25:00'])
    await picker.getByRole('button',{name:'Select S1 E2',exact:true}).click()
    assert.equal(await go.isEnabled(),true)
    await shot(page,'local-share-pinned-footer-'+key,260)
    const measure=()=>picker.evaluate(el=>{
      const rect=e=>e.getBoundingClientRect()
      const panel=el.closest('.panel'),content=el.closest('.panel-content'),list=el.querySelector('.share-episode-list')
      const buttons=el.querySelectorAll('.share-confirm-actions button')
      const [left,right]=[...buttons].map(rect)
      const last=rect(list.lastElementChild)
      return {bottom:rect(panel).bottom,footerBottom:right.bottom,footerTop:right.top,height:right.height,
        leftWidth:left.width,rightWidth:right.width,gap:right.left-left.right,outerScroll:content.scrollTop,
        outerOverflow:content.scrollHeight-content.clientHeight,innerScroll:list.scrollTop,
        innerOverflow:list.scrollHeight-list.clientHeight,lastBottom:last.bottom,listBottom:rect(list).bottom}
    })
    const view=await measure()
    assert.ok(view.footerBottom<=height-2&&view.footerBottom<=view.bottom-2&&view.height>=44,JSON.stringify({key,view}))
    assert.ok(Math.abs(view.leftWidth-view.rightWidth)<=1&&Math.abs(view.gap-12)<=1,JSON.stringify({key,view}))
    assert.ok(view.outerScroll===0&&view.outerOverflow<=1,JSON.stringify({key,view}))
    if(!extra)assert.ok(view.innerOverflow<=1&&view.lastBottom<=view.listBottom+1,JSON.stringify({key,view}))
    else{
      assert.ok(view.innerOverflow>0,JSON.stringify({key,view}))
      await list.hover()
      await page.mouse.wheel(0,190)
      await page.waitForFunction(()=>document.querySelector('.series-review .share-episode-list').scrollTop>0)
      const after=await measure()
      assert.ok(after.innerScroll>0&&after.outerScroll===0&&Math.abs(after.footerTop-view.footerTop)<=1,JSON.stringify({key,view,after}))
    }
    assert.deepEqual(await sent(page,'serverStartEpisodes'),[])
    assert.deepEqual(await sent(page,'serverShareEpisodes'),[])
    await go.click()
    assert.deepEqual(await sent(page,'serverShareEpisodes'),[{action:'serverShareEpisodes',ids:[13]}])
    assert.deepEqual(await sent(page,'serverStartEpisodes'),[])
    await page.close()
  }
})

test('Movie Details keeps the real title as readable text above metadata even if a title image is available',async t=>{
  for(const [width,height,tv] of [[953,535,false],[1440,900,false],[953,535,true]]){
    const page=await launch(t,width,height,tv)
    const requests=[]
    for(const pattern of ['**/art/4/logo*','**/matched/4/logo*']){
      await page.route(pattern,route=>{
        // This deliberately returns ordinary landscape art in the title image slot.
        requests.push(route.request().url())
        return route.fulfill({contentType:'image/jpeg',body:posterJpeg})
      })
    }
    await detailFixture(page)
    const sheet=page.locator('.detail.film')
    const title=sheet.getByRole('heading',{name:'Detour',exact:true})
    assert.equal(await title.locator('span').innerText(),'Detour')
    assert.equal(await title.locator('.title-logo').count(),0)
    await sheet.locator('.cast-photo img').first().waitFor({state:'attached'})
    const facts=sheet.locator('.facts-line')
    for(const value of ['2025','PG','25 min'])await facts.getByText(value,{exact:true}).waitFor()
    await sheet.locator('.detail-copy .progress').waitFor()
    await sheet.locator('[data-detail-play]').waitFor()
    await sheet.evaluate(el=>{el.scrollTop=0})
    const layout=await sheet.locator('.detail-copy').evaluate(copy=>{
      const span=copy.querySelector('h1 span'),line=copy.querySelector('.facts-line'),r=span.getBoundingClientRect()
      const meta=line.getBoundingClientRect(),styles=getComputedStyle(span)
      const art=document.querySelector('.film-backdrop .matched-art')
      return {top:r.top,bottom:r.bottom,left:r.left,width:r.width,height:r.height,metaTop:meta.top,metaLeft:meta.left,
        fontSize:parseFloat(styles.fontSize),clip:styles.clipPath,background:art?.naturalWidth,flow:styles.position}
    })
    assert.ok(layout.top>0&&layout.bottom<=layout.metaTop+1&&Math.abs(layout.left-layout.metaLeft)<3,JSON.stringify(layout))
    assert.ok(layout.width>65&&layout.height>20&&layout.fontSize>=24&&layout.clip==='none'&&layout.flow!=='absolute',JSON.stringify(layout))
    assert.ok(layout.background>0,JSON.stringify(layout))
    assert.deepEqual(requests,[])
    await shot(page,'movie-details-plain-title-'+width+'x'+height+'-'+(tv?'tv':'windows'),170)
    await page.close()
  }
})

test('Local Share and Cast show circular counts on modern and legacy season tabs',async t=>{
  for(const tv of [false,true]){
    const data=sharingHost(tv,false)
    const first=data.library.rows[0]
    const extras=Array.from({length:7},(_,i)=>({...data.library.items[0],id:101+i,episode:6+i}))
    data.library={...data.library,items:[...data.library.items,...extras],
      rows:[{...first,entries:[...first.entries,...extras.map((_,i)=>data.library.items.length+i)]},...data.library.rows.slice(1)]}
    const page=await launch(t,tv?960:1280,tv?540:720,tv,false,data,tv)
    for(const share of [true,false]){
      const name=share?'Share':'Cast'
      await page.locator('.navbar').getByRole('button',{name,exact:true}).click()
      if(share){
        await page.getByRole('button',{name:'Local Share',exact:true}).click()
        await page.getByRole('button',{name:/Share a movie/}).click()
      }else await page.getByRole('button',{name:'Cast a title',exact:true}).click()
      await page.getByRole('dialog',{name:share?'Local Server':'Cast',exact:true}).getByRole('button',{name:'Last Tide',exact:true}).click()
      const picker=page.locator(share?'.series-review':'.cast-episode-picker')
      const one=picker.getByRole('button',{name:'Season 1',exact:true}),two=picker.getByRole('button',{name:'Season 2',exact:true})
      assert.equal(await one.getAttribute('aria-pressed'),'true')
      assert.equal(await two.getAttribute('aria-pressed'),'false')
      for(const [tab,count] of [[one,12],[two,3]]){
        assert.equal(await tab.getAttribute('aria-description'),count+' episodes')
        assert.doesNotMatch(await tab.textContent(),/[·•]/)
        const badge=tab.locator('.season-episode-count')
        assert.equal(await badge.textContent(),String(count))
        const shape=await badge.evaluate(el=>{
          const r=el.getBoundingClientRect(),s=getComputedStyle(el),range=document.createRange()
          range.selectNodeContents(el)
          return {width:r.width,height:r.height,textWidth:range.getBoundingClientRect().width,
            font:parseFloat(s.fontSize),radius:s.borderTopRightRadius,fg:s.color,bg:s.backgroundColor}
        })
        assert.ok(Math.abs(shape.width-shape.height)<=.25&&shape.radius==='50%'&&shape.width-shape.textWidth>=4
          &&shape.font>=10&&shape.fg!==shape.bg,JSON.stringify({tv,share,count,shape}))
      }
      const fill=tab=>tab.locator('.season-episode-count').evaluate(el=>getComputedStyle(el).backgroundColor)
      const selected=await fill(one),unselected=await fill(two)
      assert.notEqual(selected,unselected)
      await shot(page,'season-count-circles-'+name.toLowerCase()+'-'+(tv?'legacy-tv':'windows'),220)
      await two.click()
      assert.equal(await two.getAttribute('aria-pressed'),'true')
      assert.equal(await one.getAttribute('aria-pressed'),'false')
      assert.equal(await fill(two),selected)
      assert.equal(await fill(one),unselected)
      await page.keyboard.press('Escape')
      if(tv){
        await page.keyboard.press('Escape')
        await page.keyboard.press('Escape')
      }
      assert.deepEqual(await sent(page,'serverShareEpisodes'),[])
      assert.deepEqual(await sent(page,'serverCastTitle'),[])
    }
    await page.close()
  }
})

test('Local Share fits five episodes and final confirmations to content but caps long lists',async t=>{
  for(const tv of [false,true]){
    const viewport=tv?[960,540]:[1440,900]
    const platform=tv?'legacy-tv':'windows'
    const counts={}
    for(const long of [false,true]){
      const data=sharingHost(tv,false)
      if(long){
        const first=data.library.rows[0]
        const added=Array.from({length:14},(_,i)=>({...data.library.items[0],id:201+i,episode:6+i}))
        data.library={...data.library,items:[...data.library.items,...added],
          rows:[{...first,entries:[...first.entries,...added.map((_,i)=>data.library.items.length+i)]},...data.library.rows.slice(1)]}
      }
      const page=await launch(t,...viewport,tv,false,data,tv)
      await page.locator('.navbar').getByRole('button',{name:'Share',exact:true}).click()
      await page.getByRole('button',{name:'Local Share',exact:true}).click()
      const panel=page.getByRole('dialog',{name:'Local Server',exact:true})
      await panel.getByRole('button',{name:/Share a movie/}).click()
      await panel.getByRole('button',{name:'Last Tide',exact:true}).click()
      const picker=panel.locator('.series-review')
      const chip=picker.getByRole('button',{name:'Select S1 E1',exact:true})
      await chip.click()
      const measures=()=>panel.evaluate(el=>{
        const box=el.getBoundingClientRect(),body=el.querySelector('.panel-content')
        const right=el.querySelector('.share-confirm-actions button:last-child').getBoundingClientRect()
        const left=el.querySelector('.share-confirm-actions button:first-child').getBoundingClientRect()
        const list=el.querySelector('.share-episode-list')
        const art=el.querySelector('.title-picture').getBoundingClientRect()
        return {x:box.x,y:box.y,height:box.height,bottom:box.bottom,width:box.width,footerGap:box.bottom-right.bottom,
          between:right.x-left.right,buttonHeight:right.height,buttonDifference:Math.abs(right.width-left.width),
          heightDifference:Math.abs(right.height-left.height),rowDifference:Math.abs(right.y-left.y),
          edgeDifference:Math.max(Math.abs(left.x-art.x),Math.abs(right.right-art.right)),
          overflow:body.scrollHeight-body.clientHeight,scroll:body.scrollTop,listOverflow:list?list.scrollHeight-list.clientHeight:null}
      })
      await shot(page,'local-share-content-fit-'+platform+'-'+(long?'long':'five'),240)
      const chooser=await measures()
      counts[long?'long':'short']=chooser
      assert.ok(chooser.footerGap>=4&&chooser.footerGap<=26&&chooser.overflow<=1&&chooser.scroll===0,JSON.stringify({platform,long,chooser}))
      assert.ok(compareButtons(chooser),JSON.stringify({platform,long,chooser}))
      assert.equal(chooser.listOverflow>1,long,JSON.stringify({platform,long,chooser}))
      if(!long){
        await picker.getByRole('button',{name:'Continue',exact:true}).click()
        assert.deepEqual(await sent(page,'serverShareEpisodes'),[{action:'serverShareEpisodes',ids:[1]}])
        assert.deepEqual(await sent(page,'serverStartEpisodes'),[])
        await patch(page,{server:{role:'off',episodeReview:true,folders:[{id:2,name:'Selected episodes',count:1}],
          items:[{...serverItems[0],id:1,reviewId:101,title:'Last Tide - S01 E01'}]}})
        await panel.getByRole('button',{name:'Start sharing',exact:true}).waitFor()
        await shot(page,'local-share-content-fit-'+platform+'-confirm',240)
        const confirm=await measures()
        assert.ok(confirm.height+40<chooser.height&&confirm.footerGap>=4&&confirm.footerGap<=28&&confirm.overflow<=1,
          JSON.stringify({platform,chooser,confirm}))
        assert.ok(compareButtons(confirm),JSON.stringify({platform,confirm}))
        assert.deepEqual(await sent(page,'serverStartEpisodes'),[])
        await panel.getByRole('button',{name:'Cancel',exact:true}).click()
        assert.deepEqual(await sent(page,'serverClear'),[{action:'serverClear'}])
      }
      await page.close()
    }
    assert.ok(counts.long.height>counts.short.height+4&&Math.abs(counts.long.x-counts.short.x)<1
      &&Math.abs(counts.long.y-counts.short.y)<1&&Math.abs(counts.long.width-counts.short.width)<1,JSON.stringify({platform,counts}))
  }
  function compareButtons(view){return view.buttonHeight>=44&&Math.abs(view.between-12)<=1&&view.buttonDifference<=1
    &&view.heightDifference<=1&&view.rowDifference<=1&&view.edgeDifference<=1}
})

test('Local Share movie actions fit just below the artwork in the library confirmation',async t=>{
  for(const tv of [false,true]){
    const [w,h]=tv?[960,540]:[1280,720]
    const page=await launch(t,w,h,tv,false,sharingHost(tv,false),tv)
    await page.locator('.navbar').getByRole('button',{name:'Share',exact:true}).click()
    await page.getByRole('button',{name:'Local Share',exact:true}).click()
    const panel=page.getByRole('dialog',{name:'Local Server',exact:true})
    await panel.getByRole('button',{name:/Share a movie/}).click()
    await panel.getByRole('button',{name:'Detour',exact:true}).click()
    assert.deepEqual(await sent(page,'serverShareTitle'),[{action:'serverShareTitle',id:4}])
    await patch(page,{server:{role:'off',folders:[{id:1,name:'Selected file',count:1}],
      items:[{...serverItems[0],id:1,reviewId:91,title:'Detour'}]}})
    await panel.getByRole('button',{name:'Start sharing',exact:true}).waitFor()
    await shot(page,'local-share-content-fit-'+(tv?'legacy-tv':'windows')+'-movie-confirm',230)
    const geometry=await panel.evaluate(menu=>{
      const art=menu.querySelector('.title-picture').getBoundingClientRect()
      const [start,cancel]=Array.from(menu.querySelectorAll('.share-confirm-actions button'),node=>node.getBoundingClientRect())
      const body=menu.querySelector('.panel-content'),box=menu.getBoundingClientRect()
      return {box:box.height,bottom:box.bottom,footGap:box.bottom-cancel.bottom,buttonGap:cancel.x-start.right,
        dx:Math.max(Math.abs(art.x-start.x),Math.abs(art.right-cancel.right)),
        dy:Math.abs(start.y-cancel.y),dw:Math.abs(start.width-cancel.width),dh:Math.abs(start.height-cancel.height),
        minTouch:Math.min(start.height,cancel.height),outside:body.scrollHeight-body.clientHeight}
    })
    assert.ok(geometry.footGap>=4&&geometry.footGap<=28&&geometry.outside<=1&&geometry.box<h*.82,JSON.stringify({tv,geometry}))
    assert.ok(geometry.dx<=1&&geometry.dy<=1&&geometry.dw<=1&&geometry.dh<=1&&geometry.minTouch>=44
      &&Math.abs(geometry.buttonGap-12)<=1,JSON.stringify({tv,geometry}))
    assert.deepEqual(await sent(page,'serverStart'),[])
    await panel.getByRole('button',{name:'Cancel',exact:true}).click()
    assert.deepEqual(await sent(page,'serverClear'),[{action:'serverClear'}])
    await page.close()
  }
})

test('Bouma Movie Details shares one content inset and an evenly spaced sidebar',async t=>{
  for(const [w,h,tv,compat] of [[953,535,false,false],[1586,992,false,false],[960,540,true,true],[1920,1080,true,false]]){
    const data=sharingHost(tv,false)
    data.library={...data.library,items:data.library.items.map(v=>v.id===4?
      {...v,title:'Bouma 2026',duration:6780000,position:4215000}:v)}
    const page=await launch(t,w,h,tv,false,data,compat)
    await detailFixture(page)
    await patch(page,{facts:{id:4,detail:{...richMovie,year:'2026',maturity:'',rating:'',advisory:'',
      description:'Bound to an estate shrouded in tragic secrets, a struggling singer journeys to a place she barely remembers, only to find the line between her past and present blurring.',
      cast:'Dileesh Pothan, Sagar Surya, Vineeth'}},streams:{...streams(),id:4,width:1920,height:1080}})
    const film=page.locator('.detail.film')
    await film.locator('.detail-art .matched-art.loaded').waitFor()
    const suffix=w+'x'+h+'-'+(tv?'tv':'windows')
    await page.mouse.move(w-2,2)
    await shot(page,'bouma-details-'+suffix,310)
    const geometry=()=>film.evaluate(el=>{
      const get=s=>el.querySelector(s)?.getBoundingClientRect()?.toJSON()
      return {rail:[...el.querySelectorAll('.detail-nav .tool')].map(n=>n.getBoundingClientRect().toJSON()),
        close:get('.detail-head>.tool'),cast:get('.detail-head [aria-label=Cast]'),settings:get('.detail-head [aria-label=Settings]'),
        title:get('h1'),ink:get('h1 span'),shareMark:get('.detail-nav [aria-label=Share] svg'),summary:get('.facts-line'),synopsis:get('.synopsis'),starring:get('.starring'),
        progress:get('.detail-copy .progress'),play:get('[data-detail-play]'),
        tracks:get('.inline-languages'),audio:get('.inline-languages .language-card:first-child'),
        subtitles:get('.inline-languages .language-card:last-child'),more:get('.title-extra h2'),
        rec:get('.recommend-track .episode-frame'),info:get('.recommend-track .episode-frame>i'),
        moreArrow:get('.recommend-track .rail-arrow.next'),toggle:get('.recommend-toggle')}
    })
    const x=n=>n.x+n.width/2,y=n=>n.y+n.height/2
    const base=await geometry(),[search,home,share]=base.rail
    assert.ok(base.rail.every(n=>n.width>=44&&n.height>=44&&Math.abs(x(n)-x(search))<.6))
    assert.ok(Math.abs((y(home)-y(search))-(y(share)-y(home)))<.6&&Math.abs(x(search)-x(base.close))<.6)
    assert.ok([base.title,base.summary,base.synopsis,base.starring,base.progress,base.play,base.audio,base.more]
      .every(n=>Math.abs(n.x-w*.097)<2),JSON.stringify({w,base}))
    assert.ok(Math.abs(base.audio.y-base.subtitles.y)<1&&Math.abs(base.audio.width-base.subtitles.width)<1
      &&Math.abs(base.audio.height-base.subtitles.height)<1&&base.audio.right<base.subtitles.x)
    if(w===1586){
      assert.ok(Math.abs(x(search)-52)<2&&Math.abs(y(search)-239)<2&&Math.abs(y(share)-414)<3)
      assert.ok(base.settings.left-base.cast.right>0&&base.settings.left-base.cast.right<8&&Math.abs(x(base.settings)-1518)<4)
      assert.ok(Math.abs(base.progress.y-469.2)<1&&Math.abs(base.progress.height-6)<.2,JSON.stringify(base.progress))
      assert.ok(Math.abs(base.play.y-496)<1&&Math.abs(base.audio.y-577.8)<1&&Math.abs(base.audio.bottom-669.8)<1,JSON.stringify(base))
      assert.ok(Math.abs(base.shareMark.width-35)<.2,JSON.stringify(base.shareMark))
    }
    const rail=film.locator('.detail-nav')
    if(tv){
      await rail.getByRole('button',{name:'Search',exact:true}).focus()
      await page.keyboard.press('ArrowDown')
      assert.equal(await page.evaluate(()=>document.activeElement.getAttribute('aria-label')),'Home')
      await page.keyboard.press('ArrowDown')
      assert.equal(await page.evaluate(()=>document.activeElement.getAttribute('aria-label')),'Share')
      await page.keyboard.press('Enter')
    }else await rail.getByRole('button',{name:'Share',exact:true}).click()
    const shareSheet=page.getByRole('dialog',{name:'Share',exact:true})
    await shareSheet.getByRole('button',{name:'Share movie',exact:true}).waitFor()
    await shareSheet.getByRole('button',{name:'Close Share',exact:true}).click()
    await film.locator('.detail-head [aria-label="Cast"]').click()
    const castSheet=page.getByRole('dialog',{name:'Cast',exact:true})
    await castSheet.getByRole('button',{name:'Device Cast',exact:true}).waitFor()
    await castSheet.getByRole('button',{name:'Start casting',exact:true}).waitFor()
    await castSheet.getByRole('button',{name:'Close Cast',exact:true}).click()
    await film.locator('.recommend-toggle').click()
    const recommendations=film.locator('[data-rail="Recommend"]')
    await recommendations.waitFor()
    await recommendations.getByRole('button',{name:'Last Tide',exact:true}).waitFor()
    await recommendations.getByRole('button',{name:'The Rain',exact:true}).waitFor()
    assert.equal(await recommendations.locator('.episode-stamp').count(),0)
    assert.equal(await recommendations.getByRole('button',{name:'Last Tide',exact:true}).locator('.progress').count(),1)
    await page.waitForTimeout(450)
    await film.evaluate(el=>el.scrollTop=0)
    await shot(page,'bouma-details-recommend-'+suffix,160)
    const rec=await geometry()
    assert.ok(Math.abs(rec.rec.x-base.title.x)<2,JSON.stringify({w,rec:rec.rec,title:base.title}))
    assert.deepEqual(rec.rail,base.rail)
    if(w===1586){
      assert.ok(Math.abs(rec.rec.y-778)<1&&Math.abs(rec.rec.bottom-920)<1,JSON.stringify(rec.rec))
      assert.ok(Math.abs(x(rec.moreArrow)-1532)<1&&Math.abs(y(rec.moreArrow)-855)<1,JSON.stringify(rec.moreArrow))
      assert.ok(Math.abs(rec.info.width-27)<1&&Math.abs(rec.info.height-27)<1,JSON.stringify(rec.info))
      await recommendations.getByRole('button',{name:'Last Tide',exact:true}).click()
      const series=page.locator('.detail.series')
      await series.waitFor()
      assert.equal(await series.locator('[data-movie-layout]').count(),0)
    }
    assert.deepEqual(await sent(page,'serverCastTitle'),[])
    assert.deepEqual(await sent(page,'serverStart'),[])
    const f=n=>n==null?null:[n.x,n.y,n.width,n.height].map(v=>Math.round(v*10)/10)
    console.log('BOUMA_GEOMETRY',suffix,JSON.stringify({...Object.fromEntries(Object.entries(base).filter(([k])=>k!=='rail').map(([k,v])=>[k,f(v)])),rail:base.rail.map(n=>[x(n),y(n)].map(v=>Math.round(v*10)/10)),recommend:f(rec.rec),arrow:f(rec.moreArrow),info:f(rec.info)}))
    await page.close()
  }
})

test('Movie Details dimensions do not drift across long, short and unknown movie metadata',async t=>{
  const listing=[
    {title:'Bouma 2026',position:90000,finished:false,facts:{...richMovie,advisory:''},color:'#334c66'},
    {title:'A journey beyond the silent shore and through the midnight streets to the coast where the last lighthouse still shines',position:0,finished:true,
      facts:{...richMovie,advisory:'A real content advisory.',description:'A very long actual synopsis that remains accessible in full beyond the three-line preview. '.repeat(12)},color:'#944b47'},
    {title:'Quiet Night',position:0,finished:false,facts:null,color:'#596334'},
  ]
  for(const [w,h,tv] of [[1586,992,false],[953,535,false],[960,540,true]]){
    let previous
    for(const [caseNumber,movie] of listing.entries()){
      const data=sharingHost(tv,false)
      data.library={...data.library,items:data.library.items.map(v=>v.id===4?{...v,title:movie.title,position:movie.position,finished:movie.finished}:v)}
      const page=await launch(t,w,h,tv,false,data,tv)
      await page.evaluate(()=>window.OpenPlayer.postMessage(JSON.stringify({action:'setting',key:'online',index:1})))
      const poster=await page.evaluate(color=>{
        const c=document.createElement('canvas');c.width=80;c.height=45
        const g=c.getContext('2d');g.fillStyle=color;g.fillRect(0,0,80,45)
        return c.toDataURL('image/jpeg').split(',')[1]
      },movie.color)
      let received=0
      await page.route(/\/(?:art\/4\/(?:hero|card)|matched\/4\/backdrop)(?:\?.*)?$/,route=>{
        received++
        return route.fulfill({contentType:'image/jpeg',body:Buffer.from(poster,'base64')})
      })
      await page.locator('.scroller [data-poster="4"] .poster-face').first().click()
      await patch(page,{facts:{id:4,detail:movie.facts,offline:!movie.facts},streams:{...streams(),id:4}})
      const film=page.locator('.detail.film')
      const heading=film.getByRole('heading',{name:movie.title,exact:true})
      await heading.waitFor()
      assert.equal(await heading.getAttribute('title'),movie.title)
      assert.equal(await heading.locator('span').textContent(),movie.title)
      if(movie.facts){
        await film.locator('.facts-line').waitFor()
        assert.equal(await film.locator('.full-details p').first().textContent(),movie.facts.description)
      }else{
        assert.equal(await film.locator('.facts-line').count(),0)
        assert.equal(await film.locator('.film-progress-space').count(),1)
      }
      await film.locator('.detail-art img.loaded').first().waitFor({state:'attached'})
      assert.ok(received>0,'distinct fixture artwork did not load')
      await page.mouse.move(w-2,2)
      await page.waitForTimeout(390)
      const dims=await film.evaluate(el=>{
        const box=s=>{const n=el.querySelector(s),q=n.getBoundingClientRect()
          return {x:q.x,y:q.y,w:q.width,h:q.height,scroll:n.scrollWidth,client:n.clientWidth}}
        return {title:box('h1'),play:box('[data-detail-play]'),
          audio:box('.inline-languages .language-card:first-child'),subtitles:box('.inline-languages .language-card:last-child'),
          share:box('.detail-nav [aria-label=Share]')}
      })
      for(const k of ['play','audio','subtitles'])assert.ok(dims[k].y+dims[k].h<=h&&dims[k].scroll<=dims[k].client+1,JSON.stringify({w,caseNumber,k,dims}))
      if(previous){
        for(const k of ['title','play','audio','subtitles','share']){
          for(const edge of ['x','y','w','h'])assert.ok(Math.abs(dims[k][edge]-previous[k][edge])<=.8,
            JSON.stringify({w,caseNumber,k,edge,actual:dims[k],reference:previous[k]}))
        }
      }else previous=dims
      if(w===1586||caseNumber===1)await shot(page,'movie-stable-'+w+'x'+h+'-'+['short','long','missing'][caseNumber],100)
      console.log('MOVIE_SLOT',JSON.stringify({w,h,caseNumber,dims}))
      await page.close()
    }
  }
})

test('Windows toolbar keeps Cast adjacent to Settings when idle, compact or blocked',async t=>{
  for(const [w,h] of [[1120,680],[860,518],[760,900]]){
    const data=sharingHost(false,false)
    const page=await launch(t,w,h,false,false,data,false,false,1.25)
    const nav=page.locator('.navbar .trailing')
    const movie=page.locator('.detail-head')
    const knob=(owner,name)=>owner.getByRole('button',{name,exact:true})
    const positions=async owner=>{
      await knob(owner,'Cast').waitFor()
      await knob(owner,'Settings').waitFor()
      await page.waitForTimeout(430)
      return owner.evaluate(root=>{
        const cast=root.querySelector('[aria-label="Cast"]')
        const settings=root.querySelector('[aria-label="Settings"]')
        const more=root.querySelector('[aria-label="More options"]')
        const a=cast.getBoundingClientRect(),b=settings.getBoundingClientRect()
        return {gap:b.left-a.right,y:Math.abs(a.y-b.y),w:a.width,h:a.height,
          adjacent:cast.nextElementSibling===settings,more:!!more,dpr:window.devicePixelRatio}
      })
    }
    const idle=await positions(nav)
    assert.equal(idle.dpr,1.25)
    assert.ok(idle.adjacent&&idle.gap>=0&&idle.gap<=8&&!idle.more&&idle.y<1,JSON.stringify({w,idle}))
    assert.equal(await page.getByRole('button',{name:'Settings',exact:true}).count(),1)
    await knob(nav,'Cast').click()
    await page.getByRole('button',{name:'Receive Cast',exact:true}).waitFor()
    await page.getByRole('button',{name:'Close Cast',exact:true}).click()
    await patch(page,{party:{role:'host',room:'ABC123',members:1}})
    const homeBusy=knob(nav,'Cast')
    await homeBusy.focus()
    assert.ok(await homeBusy.isDisabled())
    assert.equal(await homeBusy.getAttribute('aria-description'),'End Watch Party before casting.')
    await page.keyboard.press('Enter')
    assert.equal(await page.getByRole('dialog',{name:'Cast',exact:true}).count(),0)
    assert.deepEqual(await positions(nav),idle)
    await patch(page,{party:{role:'off'}})
    await detailFixture(page)
    const base=await positions(movie)
    assert.ok(base.w>=44&&base.h>=44&&base.y<1&&base.adjacent&&!base.more&&base.gap>=0&&base.gap<=8,JSON.stringify({w,base}))
    if(w>h)assert.ok(Math.abs(base.gap-idle.gap)<.5,JSON.stringify({w,base,idle}))
    const cast=knob(movie,'Cast')
    await cast.click()
    await page.getByRole('button',{name:'Start casting',exact:true}).waitFor()
    await page.getByRole('button',{name:'Close Cast',exact:true}).click()
    await patch(page,{server:{role:'host',room:'ABC123',members:1}})
    await cast.focus()
    assert.ok(await cast.isDisabled())
    assert.equal(await cast.getAttribute('aria-description'),'Disconnect Local Share before casting.')
    await page.keyboard.press('Enter')
    assert.equal(await page.getByRole('dialog',{name:'Cast',exact:true}).count(),0)
    assert.deepEqual(await positions(movie),base)
    await patch(page,{server:{role:'off'}})
    assert.ok(await cast.isEnabled())
    await knob(movie,'Settings').click()
    await page.getByRole('button',{name:'Title options',exact:true}).waitFor()
    for(const name of ['serverCastTitle','serverCast','serverStart','host','screenCast'])assert.deepEqual(await sent(page,name),[])
    await page.close()
  }
})

test('Home Continue Watching never overlaps when a widened card changes shelf order',async t=>{
  for(const [w,h,tv] of [[1120,680,false],[860,518,false],[960,540,true]]){
    const data=sharingHost(tv,false)
    const movies=[
      {...items[1],title:'Evening Tide',id:41,position:125000},
      {...items[2],title:'Night Train',id:42,position:60000,duration:6300000},
      {...items[3],title:'Local Title',id:43,position:0}
    ]
    const watching={title:'Continue Watching',rows:[0,1]}
    const local={title:'Local',rows:[2]}
    const library={items:movies,rows:movies.map((_,i)=>({current:i,entries:[i]})),shelves:[watching,local]}
    const page=await launch(t,w,h,tv,false,data,false,true,1.25)
    // A wide source on one card, orange local fallback on the other.
    const wide=await page.evaluate(()=>{
      const art=document.createElement('canvas')
      art.width=360;art.height=100
      const x=art.getContext('2d')
      x.fillStyle='#241909';x.fillRect(0,0,360,100)
      x.fillStyle='#e7801e';x.fillRect(16,14,328,72)
      return art.toDataURL('image/jpeg').split(',')[1]
    })
    await page.route('**/art/41/card',route=>route.fulfill({contentType:'image/jpeg',body:Buffer.from(wide,'base64')}))
    await patch(page,{library})
    const rail=page.locator('[data-rail="Continue Watching"]')
    const first=rail.locator('[data-poster="41"] .poster-face')
    const second=rail.locator('[data-poster="42"] .poster-face')
    await first.scrollIntoViewIfNeeded()
    await first.locator('img.art.loaded').waitFor()
    await second.locator('.missing-cover').waitFor()
    await page.waitForTimeout(300)
    const geometry=()=>rail.evaluate(el=>{
      const boxes=[...el.querySelectorAll('.poster-surface')].map(n=>n.getBoundingClientRect())
      return {gap:boxes[1].left-boxes[0].right,w:boxes[0].width,other:boxes[1].width}
    })
    const initial=await geometry()
    assert.ok(initial.gap>=7,JSON.stringify({w,initial}))
    const b=await first.boundingBox()
    // Point inside the visible card without scrolling any further.
    await page.mouse.move(b.x+b.width*.33,Math.max(72,b.y+b.height*.2))
    await page.waitForTimeout(390)
    const expanded=await geometry()
    assert.ok(expanded.w>initial.w*1.5&&Math.abs(expanded.gap-initial.gap)<.6,JSON.stringify({w,expanded,initial}))
    await shot(page,'home-continue-watching-separated-'+w+'x'+h+'-hover',0)
    await patch(page,{library:{...library,items:movies.map(v=>v.id===41?{...v,position:v.position+1000}:v)}})
    assert.equal(await rail.locator('.poster[data-expanded]').count(),1)
    await rail.evaluate(el=>{
      window.watchingGaps=[]
      function sample(){
        const [a,b]=[...el.querySelectorAll('.poster-surface')].map(n=>n.getBoundingClientRect())
        if(a?.width&&b?.width)window.watchingGaps.push(b.left-a.right)
        window.watchingFrame=requestAnimationFrame(sample)
      }
      sample()
    })
    if(!tv&&w===1120){
      await page.mouse.move(2,2)
      await page.waitForTimeout(340)
      await page.mouse.move(b.x+b.width*.33,Math.max(72,b.y+b.height*.2))
      await page.waitForTimeout(45)
      await page.setViewportSize({width:860,height:518})
      await page.waitForTimeout(270)
      await page.mouse.move(2,2)
      await page.setViewportSize({width:w,height:h})
      await page.waitForTimeout(380)
      assert.ok(await page.evaluate(()=>window.watchingGaps.length>4&&Math.min(...window.watchingGaps)>=7))
      const after=await first.boundingBox()
      await page.mouse.move(after.x+after.width*.33,Math.max(72,after.y+after.height*.2))
      await page.waitForTimeout(390)
      assert.equal(await rail.locator('.poster[data-expanded]').count(),1)
      await page.evaluate(()=>{window.watchingGaps=[]})
    }
    // Swap the existing React keys while the first card still paints wide.
    await patch(page,{library:{...library,shelves:[{...watching,rows:[1,0]},local]}})
    await page.waitForTimeout(420)
    const gaps=await page.evaluate(()=>{cancelAnimationFrame(window.watchingFrame);return window.watchingGaps})
    assert.ok(gaps.length>4&&Math.min(...gaps)>=initial.gap-.7,JSON.stringify({w,h,minimum:Math.min(...gaps),initial}))
    assert.equal(await rail.locator('.poster-face').first().getAttribute('aria-label'),'Night Train')
    if(!tv){
      await second.getByText('1:00 / 1:45:00',{exact:true}).waitFor()
      await second.locator('.progress').waitFor()
    }else{
      await second.focus()
      await page.keyboard.press('ArrowRight')
      assert.equal(await page.evaluate(()=>document.activeElement.getAttribute('aria-label')),'Evening Tide')
    }
    await shot(page,'home-continue-watching-separated-'+w+'x'+h+'-reordered',0)
    await page.locator('[data-rail="Local"]').getByRole('button',{name:'Local Title',exact:true}).waitFor()
    for(const action of ['play','watching','serverCastTitle'])assert.deepEqual(await sent(page,action),[])
    await page.close()
  }
})

test('Closing pending Player Cast or Watch Party cancels only that request',async t=>{
  for(const tv of [false,true])for(const cast of [true,false]){
    const initial=structuredClone(sharingHost(tv,false))
    if(!cast)initial.library.items[0].stream=true
    const page=await launch(t,1280,720,tv,false,initial)
    const player=page.locator('.player'),name=cast?'Cast':'Watch Party'
    const dialog=player.getByRole('dialog',{name,exact:true})
    const control=label=>dialog.getByRole('button',{name:label,exact:true})
    const subject=cast?'server':'party'
    const controls=()=>page.evaluate(()=>window.commands.filter(c=>['serverClear','serverLeave','leave'].includes(c.action)))
    const sendName=cast?'serverCast':'shareMoment'
    const dismiss=async action=>{
      if(action==='Escape')await page.keyboard.press('Escape')
      else await control(action==='Cancel'?'Cancel':'Close '+name).click()
      await dialog.waitFor({state:'hidden'})
    }
    const open=async (label=name)=>{
      await player.getByRole('button',{name:label,exact:true}).click()
      await dialog.waitFor()
    }
    const start=async()=>{
      const old=(await sent(page,sendName)).length
      if(cast){await control('Start casting').click();await control('Video & Audio').click()}
      else{
        await control('Watch only').click()
        await control('Host this stream').click()
      }
      assert.equal((await sent(page,sendName)).length,old+1)
    }
    const pending=async()=>{
      await patch(page,{[subject]:{role:'off',connecting:true}})
      await control('Cancel').waitFor()
    }
    await patch(page,{video:{...video(),...(!cast?{torrent:true}:{})},server:{role:'off'},party:{role:'off'}})
    await open()
    await dismiss('X')
    assert.deepEqual(await controls(),[])

    for(const [action,acknowledged] of [['X',false],['Escape',false],['X',true],['Escape',true],['Cancel',true]]){
      await open()
      const old=(await controls()).length
      await start()
      if(acknowledged)await pending()
      await dismiss(action)
      assert.deepEqual((await controls()).slice(old),[{action:cast?(action==='Cancel'?'serverLeave':'serverClear'):'leave'}],
        JSON.stringify({tv,name,action,acknowledged}))
      await patch(page,{[subject]:{role:'off'}})
    }

    // Failed startup and closing controls for a successful session don't stop anything else.
    await open()
    await start()
    await pending()
    await patch(page,{[subject]:{role:'off',message:'Fixture did not start.'}})
    await dialog.getByRole('alert').waitFor()
    const before=(await controls()).length
    await dismiss('X')
    assert.equal((await controls()).length,before)
    await patch(page,{[subject]:{role:'off'}})

    await open()
    await start()
    await pending()
    const active=cast?
      {role:'host',room:'D01A7C',castSourceId:1,code:'12345678',members:0,items:[{id:1,castAt:327000,title:'Fixture',audioOnly:false}]}:
      {role:'host',room:'D01A7C',title:'Fixture',members:0}
    await patch(page,{[subject]:active})
    const stop=cast?'Stop casting':'Stop sharing'
    await control(stop).waitFor()
    for(const action of ['X','Escape']){
      await dismiss(action)
      assert.equal((await controls()).length,before)
      await open(cast?'Casting':name)
      await control(stop).waitFor()
    }
    await control(stop).click()
    assert.deepEqual((await controls()).slice(before),[{action:cast?'serverLeave':'leave'}])
    await page.close()
  }
})


test('Local Share keyboard enters episode selection with a focused, actionable episode',async t=>{
  for(const [tv,w,h] of [[false,1120,680],[true,960,540]]){
    const page=await launch(t,w,h,tv,false,sharingHost(tv,false))
    const remote=key=>tv?patch(page,{key}):page.keyboard.press(key)
    const press=async button=>{await button.focus();await remote('Enter')}
    const home=page.locator('.navbar').getByRole('button',{name:'Share',exact:true})
    await home.focus()
    await remote('Tab')
    await press(home)
    await press(page.getByRole('button',{name:'Local Share',exact:true}))
    const local=page.getByRole('dialog',{name:'Local Server',exact:true})
    await press(local.getByRole('button',{name:/Share a movie/}))
    const series=local.getByRole('button',{name:'Last Tide',exact:true})
    await press(series)
    const panel=local.locator('.series-review[data-selecting=true]')
    const first=panel.getByRole('button',{name:'Select S1 E1',exact:true})
    const second=panel.getByRole('button',{name:'Select S1 E2',exact:true})
    const focused=node=>node.evaluate(el=>el===document.activeElement)
    await page.waitForFunction(()=>document.activeElement?.getAttribute('aria-label')==='Select S1 E1')
    await remote('Enter')
    assert.equal(await first.getAttribute('aria-pressed'),'true')
    assert.ok(await focused(first))
    await remote('ArrowRight')
    assert.ok(await focused(second))
    await remote('Enter')
    assert.equal(await first.getAttribute('aria-pressed'),'true')
    assert.equal(await second.getAttribute('aria-pressed'),'true')
    assert.ok(await focused(second))
    await local.getByRole('button',{name:'Back',exact:true}).click()
    await series.waitFor()
    // The mouse-open path is left alone rather than forcing a keyboard focus ring.
    await series.click()
    await first.waitFor()
    assert.equal(await page.locator('body').getAttribute('data-remote'),'false')
    assert.equal(await focused(first),false)
    assert.deepEqual(await sent(page,'serverShareEpisodes'),[])
    assert.deepEqual(await sent(page,'serverStartEpisodes'),[])
    await page.close()
  }
})

test('Home Finder hardware Back restores Share and filters stale errors by service',async t=>{
  for(const [tv,w,h] of [[false,1120,680],[true,960,540]]){
    const page=await launch(t,w,h,tv,false,sharingHost(tv,false))
    const remote=key=>tv?patch(page,{key}):page.keyboard.press(key)
    const press=async button=>{await button.focus();await remote('Enter')}
    const back=()=>tv?patch(page,{back:true}):remote('Escape')
    const share=page.locator('.navbar').getByRole('button',{name:'Share',exact:true})
    const menu=page.getByRole('dialog',{name:'Share',exact:true})
    const opener=menu.getByRole('button',{name:'Find a server',exact:true})
    const finder=page.getByRole('dialog',{name:'Find a server',exact:true})
    await share.focus()
    await remote('Tab')
    await press(share)
    await press(opener)
    const room='F0A9CD'
    await patch(page,{server:{role:'off',rooms:[room]}})
    await page.waitForFunction(()=>window.commands.some(c=>c.action==='discover'))
    await patch(page,{nearby:{rooms:[room]}})
    const local=finder.getByRole('button',{name:/F0A9CD.*Local Share/})
    const party=finder.getByRole('button',{name:/F0A9CD.*Watch Party/})
    await press(party)
    const partyError='Wrong Watch Party code.'
    const localError='Wrong Local Share code.'
    await finder.getByRole('textbox',{name:'Pairing code'}).fill('00001234')
    await press(finder.getByRole('button',{name:'Join',exact:true}))
    await patch(page,{party:{role:'off',message:partyError}})
    await finder.getByRole('alert').filter({hasText:partyError}).waitFor()
    await press(local)
    assert.equal(await finder.getByRole('alert').filter({hasText:partyError}).count(),0)
    assert.equal((await sent(page,'join')).length,1)
    assert.deepEqual(await sent(page,'serverJoin'),[])
    await finder.getByRole('textbox',{name:'Server code'}).fill('00002345')
    await press(finder.getByRole('button',{name:'Connect',exact:true}))
    await patch(page,{server:{role:'off',rooms:[room],message:localError}})
    await finder.getByRole('alert').filter({hasText:localError}).waitFor()
    await press(party)
    assert.equal(await finder.getByRole('alert').filter({hasText:localError}).count(),0)
    assert.equal((await sent(page,'serverJoin')).length,1)
    await back()
    await opener.waitFor()
    await page.waitForFunction(()=>document.activeElement?.getAttribute('aria-label')==='Find a server')
    await press(opener)
    await finder.getByRole('heading',{name:'Nearby servers'}).waitFor()
    await press(finder.getByRole('button',{name:'Close Find a server',exact:true}))
    await finder.waitFor({state:'detached'})
    assert.equal(await menu.isVisible(),false)
    await page.waitForFunction(()=>document.activeElement?.getAttribute('aria-label')==='Share')
    await page.close()
  }
})

test('Android TV Local Share footer stays aligned as remote focus moves',async t=>{
  for(const [w,h] of [[1280,720],[853,480]]){
    const page=await launch(t,w,h,true,false,sharingHost(true,false))
    await page.emulateMedia({reducedMotion:'reduce'})
    const remote=key=>patch(page,{key})
    const open=async button=>{await button.focus();await remote('Enter')}
    const share=page.locator('.navbar').getByRole('button',{name:'Share',exact:true})
    await share.focus()
    await remote('Tab')
    await open(share)
    await open(page.getByRole('button',{name:'Local Share',exact:true}))
    const local=page.getByRole('dialog',{name:'Local Server',exact:true})
    await open(local.getByRole('button',{name:/Share a movie/}))
    const button=name=>local.getByRole('button',{name,exact:true})
    async function alignment(name){
      const first=button(name),cancel=button('Cancel')
      await first.waitFor()
      for(const control of [first,cancel]){
        await control.focus()
        assert.ok(await control.evaluate(el=>{const s=getComputedStyle(el);return el===document.activeElement&&(s.outlineStyle!=='none'||s.boxShadow.includes('inset'))}))
        const [a,b]=await Promise.all([first.boundingBox(),cancel.boundingBox()])
        assert.ok(Math.abs(a.width-b.width)<.15&&Math.abs(a.height-b.height)<.15&&Math.abs(a.y-b.y)<.15,
          JSON.stringify({w,h,name,a,b}))
        assert.ok(Math.abs(b.x-a.x-a.width-12)<.2&&a.height>=44&&b.height>=44)
        assert.ok(a.y>=0&&a.y+a.height<=h&&b.x+b.width<=w+1)
      }
    }
    await open(button('Detour'))
    await patch(page,{server:{role:'off',items:[{id:4,title:'Detour',duration:1467000,reviewId:25}],
      folders:[{id:1,name:'Selected movie',count:1}]}})
    await alignment('Start sharing')
    await open(button('Cancel'))
    await patch(page,{server:{role:'off'}})
    await open(button('Last Tide'))
    const firstEpisode=button('Select S1 E1')
    await firstEpisode.waitFor()
    await open(firstEpisode)
    assert.equal(await firstEpisode.getAttribute('aria-pressed'),'true')
    await alignment('Continue')
    assert.deepEqual(await sent(page,'serverStart'),[])
    assert.deepEqual(await sent(page,'serverShareEpisodes'),[])
    await page.close()
  }
})

test('Movie Share Watch Party child uses the same anchored frame and pins its action',async t=>{
  for(const [w,h,tv,id,compat] of [[1585,992,false,4],[1280,720,true,4],[853,480,true,4,true],[960,540,false,3]]){
    const page=await launch(t,w,h,tv,false,sharingHost(tv,false),compat)
    await page.emulateMedia({reducedMotion:'reduce'})
    await page.locator('.scroller [data-poster="'+id+'"] .poster-face').first().click()
    const details=page.locator('.detail.film')
    const share=details.locator('.detail-nav [aria-label="Share"]')
    const visibleFrame=async pane=>{
      await pane.waitFor()
      await pane.evaluate(el=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
      return pane.boundingBox()
    }
    await share.click()
    const opener=page.getByRole('dialog',{name:'Share',exact:true})
    const before=await visibleFrame(opener)
    const watch=opener.getByRole('button',{name:'Watch Party',exact:true})
    await watch.click()
    const party=page.getByRole('dialog',{name:'Watch Party',exact:true})
    const after=await visibleFrame(party)
    for(const prop of ['x','y','width','height'])assert.ok(Math.abs(after[prop]-before[prop])<.7,JSON.stringify({w,h,prop,before,after}))
    assert.ok(after.x>=0&&after.y>=0&&after.x+after.width<=w+1&&after.y+after.height<=h+1)
    assert.equal(await party.locator('.movie-share-outline').getAttribute('aria-hidden'),'true')
    assert.equal(await party.locator('.movie-share-outline button').count(),0)
    await party.getByRole('heading',{name:'Watch Party',exact:true}).waitFor()
    const host=party.getByRole('button',{name:'Host this video',exact:true})
    assert.ok(await host.isDisabled())
    const bounds=await host.boundingBox()
    assert.ok(bounds.height>=44&&bounds.y+bounds.height<=after.y+after.height+.1,JSON.stringify({w,h,bounds,after}))
    await patch(page,{nearby:{rooms:Array.from({length:10},(_,i)=>'AB120'+i)}})
    const inner=party.locator('.movie-party-scroll')
    const clip=await inner.evaluate(el=>{
      const initial=el.scrollTop
      el.scrollTop=el.scrollHeight
      return {before:initial,after:el.scrollTop,box:el.clientHeight,height:el.scrollHeight}
    })
    assert.ok(clip.height>clip.box&&clip.after>clip.before,JSON.stringify({w,h,clip}))
    assert.deepEqual(await host.boundingBox(),bounds)
    assert.deepEqual(await visibleFrame(party),after)
    assert.deepEqual(await sent(page,'host'),[])
    assert.deepEqual(await sent(page,'join'),[])
    await party.getByRole('button',{name:'Close Watch Party',exact:true}).click()
    await party.waitFor({state:'hidden'})
    assert.deepEqual(await sent(page,'leave'),[])
    await share.click()
    await visibleFrame(opener)
    await opener.getByRole('button',{name:'Watch Party',exact:true}).click()
    await patch(page,{party:{role:'off',connecting:true}})
    const cancel=party.getByRole('button',{name:'Cancel',exact:true})
    await cancel.waitFor()
    const pending=await visibleFrame(party)
    assert.ok(Math.abs(pending.height-before.height)<.7&&Math.abs(pending.width-before.width)<.7)
    const x=await cancel.boundingBox()
    assert.ok(x.height>=44&&x.y+x.height<=pending.y+pending.height)
    await page.keyboard.press('Escape')
    await party.waitFor({state:'hidden'})
    assert.deepEqual(await sent(page,'leave'),[{action:'leave'}])
    await patch(page,{party:{role:'off'}})
    await page.getByRole('button',{name:'Close details',exact:true}).click()
    await page.locator('.navbar').getByRole('button',{name:'Share',exact:true}).click()
    await page.getByRole('dialog',{name:'Share',exact:true}).getByRole('button',{name:'Watch Party',exact:true}).click()
    await party.waitFor()
    assert.equal(await party.getAttribute('data-movie-share-child'),null)
    assert.equal(await party.locator('.movie-share-outline').count(),0)
    await page.close()
  }
})

test('Local Share movie confirmation shows the known title and aligns artwork and equal buttons',async t=>{
  for(const [w,h,tv,blank] of [[1440,900,false,false],[1280,720,true,true]]){
    const data=structuredClone(sharingHost(tv,false))
    if(blank)data.library.items[3].title=' '
    const page=await launch(t,w,h,tv,false,data)
    await page.emulateMedia({reducedMotion:'reduce'})
    await page.locator('.navbar').getByRole('button',{name:'Share',exact:true}).click()
    await page.getByRole('button',{name:'Local Share',exact:true}).click()
    const dialog=page.getByRole('dialog',{name:'Local Server',exact:true})
    await dialog.getByRole('button',{name:/Share a movie/}).click()
    await dialog.locator('[data-share-item="4"]').click()
    await patch(page,{server:{role:'off',items:[{...serverItems[0],id:4,title:'Detour',reviewId:25}],
      folders:[{id:1,name:'Selected movie',count:1}]}})
    await dialog.getByRole('button',{name:'Start sharing',exact:true}).waitFor()
    await dialog.locator('.single-review .share-preview-title').getByText('Detour',{exact:true}).waitFor()
    assert.equal(await dialog.getByText('Only this file',{exact:true}).count(),0)
    const positions=await dialog.evaluate(el=>{
      const snap=n=>{const r=n.getBoundingClientRect();return {x:r.x,y:r.y,w:r.width,h:r.height,r:r.right,b:r.bottom}}
      const art=el.querySelector('.title-picture'),title=el.querySelector('.share-preview-title'),[a,b]=el.querySelectorAll('.share-confirm-actions button')
      return {art:snap(art),title:snap(title),a:snap(a),b:snap(b),panel:snap(el)}
    })
    const {art,title,a,b,panel}=positions
    assert.ok(title.h>10&&title.y>=art.b&&Math.abs(title.x-art.x)<1,JSON.stringify({w,positions}))
    assert.ok(Math.abs(art.x-a.x)<1&&Math.abs(art.r-b.r)<1&&Math.abs(a.w-b.w)<.2&&Math.abs(a.y-b.y)<.2)
    assert.ok(Math.abs(b.x-a.r-12)<.2&&Math.abs(a.h-b.h)<.2&&a.h>=44&&b.b<panel.b)
    if(w===1440)assert.ok(Math.abs(art.w-474.6)<1&&Math.abs(art.h-202.8)<1,JSON.stringify(positions))
    assert.deepEqual(await sent(page,'serverShareTitle'),[{action:'serverShareTitle',id:4}])
    assert.deepEqual(await sent(page,'serverStart'),[])
    await dialog.getByRole('button',{name:'Cancel',exact:true}).click()
    await page.close()
  }
})

test('Reference movie popovers at original screen sizes',async t=>{
  for(const [w,h,name] of [[1228,757,'Cast'],[1223,767,'Share']]){
    const tv=false,compat=false
    const data=sharingHost(tv,false)
    data.library={...data.library,items:data.library.items.map(v=>v.id===4?
      {...v,title:'Bouma 2026',duration:6780000,position:4215000}:v)}
    const page=await launch(t,w,h,tv,false,data,compat)
    await detailFixture(page)
    await patch(page,{facts:{id:4,detail:{...richMovie,year:'2026',maturity:'',rating:'',advisory:'',
      description:'Bound to an estate shrouded in tragic secrets, a struggling singer journeys to a place she barely remembers, only to find the line between her past and present blurring.',
      cast:'Dileesh Pothan, Sagar Surya, Vineeth'}},streams:{...streams(),id:4,width:1920,height:1080}})
    const film=page.locator('.detail.film')
    await film.locator('.detail-art .matched-art.loaded').waitFor()

    if(name==='Share')await film.locator('.recommend-toggle').click()
    await film.locator('[aria-label="'+name+'"]').first().click()
    const panel=page.getByRole('dialog',{name,exact:true})
    await panel.locator('.title-picture').waitFor()
    await shot(page,'ref-'+name,500)
    const boxes=await panel.evaluate(el=>[el,el.querySelector('.title-picture'),...el.querySelectorAll('.title-options button')].map(n=>{
      const {x,y,width,height}=n.getBoundingClientRect()
      return [x,y,width,height].map(Math.round)
    }))
    console.log(name,JSON.stringify(boxes))
    assert.equal(boxes.length,4)
    assert.ok(boxes[0][0]+boxes[0][2]<w&&boxes[0][1]+boxes[0][3]<h)
    assert.equal(boxes[2][1],boxes[3][1])
    await page.close()
  }
})
