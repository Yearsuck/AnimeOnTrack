function(cfg){
var undoRef=null;
try{
  if(/just a moment|un momento|attention required|checking your browser/i.test(document.title||'')) return 'challenge';
  var W=window, BAR=34;
  undoRef=function(){ if(typeof undo==='function') undo(); };
  if(W.__aotClean){
    if(W.__aotClean.apply()) return 'already';
    W.__aotClean.undo(); return 'noplayer';
  }
  if(!document.body) return 'noplayer';
  // Half a page may show an ad before the player, and the pick stays. A page that goes on
  // loading its ads for long is not waited for.
  if(document.readyState==='loading'&&performance.now()<1500) return 'noplayer';

  function q(sel){
    sel=String(sel).replace(/^\s+|\s+$/g,'');
    var parent=false;
    if(sel.charAt(sel.length-1)==='<'){parent=true;sel=sel.slice(0,-1).replace(/\s+$/,'');}
    var e=null; try{e=document.querySelector(sel);}catch(x){}
    return parent&&e?e.parentElement:e;
  }
  function qa(sel){
    sel=String(sel).replace(/^\s+|\s+$/g,'');
    var parent=false;
    if(sel.charAt(sel.length-1)==='<'){parent=true;sel=sel.slice(0,-1).replace(/\s+$/,'');}
    var l;
    try{l=document.querySelectorAll(sel);}catch(x){return [];}
    if(!parent) return Array.prototype.slice.call(l);
    var res=[],i;
    for(i=0;i<l.length;i++){
      var p=l[i].parentElement;
      if(p&&res.indexOf(p)<0) res.push(p);
    }
    return res;
  }
  function big(e){ if(!e||e===document.body||e===document.documentElement) return false;
    var r=e.getBoundingClientRect(); return r.width>=150&&r.height>=80; }
  function area(e){ var r=e.getBoundingClientRect(); return r.width*r.height; }

  var S={player:null,media:null,sw:[],seen:[]};
  // Everything that has to be taken back with the layout.
  var offs=[];
  function on(t,type,fn,capture){
    t.addEventListener(type,fn,capture);
    offs.push(function(){ t.removeEventListener(type,fn,capture); });
  }
  var sizes=null;

  function findPlayer(){
    var i,e;
    for(i=0;i<cfg.players.length;i++){ e=q(cfg.players[i]); if(big(e)) return e; }
    var best=null,ba=0,m=document.querySelectorAll('iframe,video');
    for(i=0;i<m.length;i++){
      if(!usable(m[i])) continue;
      var r=m[i].getBoundingClientRect(), a=r.width*r.height;
      if(a>ba&&r.width>=200&&r.height>=110){ba=a;best=m[i];}
    }
    return best;
  }
  // "Watch X English Subbed for Free at Y": the bar says the show and the episode.
  function trim(t){
    return t.replace(/^(watch|ver)\s+/i,'').replace(/\s+(anime\s+)?(english\s+(subbed|dubbed)|sub\s+espa(ñ|n)ol)(\s.*)?$/i,'')||t;
  }
  function pickTitle(){
    var h=document.querySelector('h1'), t=h&&(h.textContent||'').replace(/\s+/g,' ').replace(/^\s+|\s+$/g,'');
    if(t&&t.length<160) return trim(t);
    t=(document.title||'').replace(/\s+/g,' ');
    var parts=t.split(/\s+[-|–—·]\s+/);
    if(parts.length>1) parts.pop();
    return trim(parts.join(' - ')||t);
  }
  function markChain(el,cls){
    for(var n=el;n&&n!==document.documentElement;n=n.parentElement) n.classList.add(cls);
  }
  function undo(){
    var i,l;
    while(offs.length){ try{ offs.pop()(); }catch(e){} }
    if(sizes){ sizes.disconnect(); sizes=null; }
    var st=document.getElementById('aot-style'); if(st) st.parentNode.removeChild(st);
    var bar=document.getElementById('aot-bar'); if(bar) bar.parentNode.removeChild(bar);
    l=document.querySelectorAll('.aot-keep,.aot-player,.aot-sw,.aot-main,.aot-wrap,[data-aot-hide],[data-aot-sw],[data-aot-show]');
    for(i=0;i<l.length;i++){
      l[i].classList.remove('aot-keep','aot-player','aot-sw','aot-skin','aot-main','aot-wrap');
      l[i].removeAttribute('data-aot-hide'); l[i].removeAttribute('data-aot-show');
      if(l[i].getAttribute('data-aot-sw')){ l[i].style.cssText=l[i].getAttribute('data-aot-css')||''; l[i].removeAttribute('data-aot-sw'); l[i].removeAttribute('data-aot-css'); }
    }
    var root=document.documentElement;
    root.classList.remove('aot-playing');
    root.style.removeProperty('--aot-sw');
    root.style.removeProperty('--aot-cap');
  }
  // The sites style their players with !important too (AnimeYT keeps a 16:9 box that ran off the
  // window): the id in :not() outranks any class selector of theirs.
  function rule(sel,body){ return ':root '+sel+':not(#aot-x){'+body.split(';').join('!important;')+'!important}'; }
  function css(){
    var full='width:100%;height:calc(100% - '+BAR+'px - var(--aot-sw,0px));max-width:none;max-height:none;min-width:0;min-height:0';
    var reset='transform:none;translate:none;scale:none;margin:0;border:0;float:none;aspect-ratio:auto;box-sizing:border-box';
    var sw='.aot-sw', skin='.aot-sw.aot-skin';
    function ctl(state){
      return ['a','button','select'].map(function(t){ return ':root '+skin+' '+t+state+':not(#aot-x)'; }).join(',');
    }
    return 'html,body{margin:0!important;padding:0!important;overflow:hidden!important;background:#000!important;height:100%!important}'
    +'[data-aot-hide]{display:none!important}'
    +'.aot-keep{transform:none!important;background:#000!important;filter:none!important;backdrop-filter:none!important;perspective:none!important;contain:none!important;will-change:auto!important}'
    +rule('[data-aot-show]','display:block;visibility:visible')
    // Width and height, not right and bottom: an iframe or a video keeps its own 300x150 with those.
    +rule('.aot-player','position:fixed;top:'+BAR+'px;left:0;right:auto;bottom:auto;'+full+';padding:0;'+reset+';display:block;overflow:hidden;background:#000;z-index:2147483000')
    +rule('.aot-player:fullscreen','top:0;height:100%')
    +rule('.aot-wrap','position:static;transform:none;filter:none;perspective:none;contain:none;will-change:auto')
    // No display here: a site hides the player of the server that is not on.
    +rule('.aot-main:not(.aot-player)','position:absolute;top:0;left:0;width:100%;height:100%;max-width:none;max-height:none;min-width:0;min-height:0;padding:0;'+reset)
    // A page in a frame that is 16:9 by its width (Gogoanime) ran off the bottom of a wide window,
    // controls and subtitles with it, and stuck to the top of a tall one. A video fits itself.
    +rule('iframe.aot-main:not(.aot-player)','right:0;bottom:0;margin:auto;width:min(100%,calc((100vh - '+BAR+'px - var(--aot-sw,0px)) * 16 / 9));height:min(100%,56.25vw)')
    +rule('.aot-player:fullscreen iframe.aot-main','width:100%;height:100%')
    +rule(sw,'position:fixed;left:0;right:0;width:auto;max-width:none;margin:0;box-sizing:border-box;overflow-x:hidden;overflow-y:auto;max-height:var(--aot-cap,22vh);background:#0d0d10;color:#e8e8ee;border:0;border-radius:0;border-top:1px solid #26262c;z-index:2147483600;pointer-events:auto;transition:opacity .25s')
    +'.aot-sw *{pointer-events:auto!important}'
    +'.aot-sw :focus-visible{outline:2px solid #fff!important;outline-offset:1px!important}'
    // One line when they fit, a tidy wrap when not, never a sideways scroll.
    +'.aot-sw,.aot-sw ul,.aot-sw ol,.aot-sw nav,.aot-sw div{flex-wrap:wrap!important;white-space:normal!important}'
    +ctl('')+'{background-color:#1d1d23!important;background-image:none!important;color:#e8e8ee!important;border:1px solid #34343d!important;border-radius:7px!important;box-shadow:none!important;text-shadow:none!important;text-decoration:none!important;cursor:pointer!important;white-space:nowrap!important}'
    +ctl(':hover')+'{background-color:#2b2b33!important;border-color:#4a4a55!important}'
    +ctl('.active')+',:root '+skin+' .active>a:not(#aot-x),:root '+skin+' .active>button:not(#aot-x){background-color:#c62f3b!important;border-color:#e0505b!important;color:#fff!important}'
    +ctl(':focus-visible')+'{outline:2px solid #fff!important;outline-offset:1px!important}'
    // "Expand" and "Turn off light" of the theme of AnimeFenix: nothing to do here.
    +'.aot-sw .iconx{display:none!important}'
    // TioAnime writes "OPCION 1" and keeps the name of the server in a title.
    +'.aot-sw a[data-original-title]:not([data-original-title=""])>span{display:none!important}'
    +'.aot-sw a[data-original-title]::after{content:attr(data-original-title)}'
    // AnimeFLV, "OPCION 1" too, with the name in a box that shows on hover.
    +'.aot-sw .button-container{position:relative!important}'
    +'.aot-sw .tooltip-text:not(:empty)+button{font-size:0!important}'
    // The arrow of that box hung under the bar and gave it a scrollbar.
    +'.aot-sw .tooltip-text::before,.aot-sw .tooltip-text::after{content:none!important}'
    +'.aot-sw .button-container>.tooltip-text{all:unset!important;position:absolute!important;inset:0!important;display:flex!important;align-items:center!important;justify-content:center!important;color:#fff!important;font:700 13px system-ui,Segoe UI,sans-serif!important;pointer-events:none!important;z-index:1!important}'
    +'.aot-sw:has(>button.srv){padding:4px 14px!important}'
    +'#aot-bar{position:fixed;top:0;left:0;right:0;height:'+BAR+'px;box-sizing:border-box;padding:0 14px;background:#0d0d10;color:#e8e8ee;font:600 13px/'+BAR+'px system-ui,Segoe UI,sans-serif;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;z-index:2147483647;border-bottom:1px solid #26262c;pointer-events:none;transition:opacity .25s}'
    // Out of the way while the video runs; nothing moves and every button stays where it is.
    +'.aot-playing #aot-bar,.aot-playing .aot-sw{opacity:.4!important}'
    +'.aot-playing .aot-sw:hover,.aot-playing .aot-sw:focus-within{opacity:1!important}'
    +'@media (prefers-reduced-motion:reduce){#aot-bar,.aot-sw{transition:none!important}}';
  }
  function shownByLayout(el){ return getComputedStyle(el).display!=='none'; }
  // A site hides its server list, or a box around it, in a narrow window (JKAnime). Asked when
  // docked, and after a resize for those that were seen before it: a tab the site hides stays hidden.
  function reveal(el){
    var n;
    for(n=el;n&&n!==document.body;n=n.parentElement) n.removeAttribute('data-aot-show');
    for(n=el;n&&n!==document.body;n=n.parentElement) if(!shownByLayout(n)) n.setAttribute('data-aot-show','1');
  }
  function dockSwitchers(player){
    var i,j,els=[],all=[];
    for(i=0;i<cfg.switchers.length;i++){ all=all.concat(qa(cfg.switchers[i])); }
    for(i=0;i<all.length;i++){
      var e=all[i], ok=e!==player&&!player.contains(e)&&!e.contains(player);
      for(j=0;ok&&j<all.length;j++){ if(all[j]!==e&&all[j].contains(e)) ok=false; }
      if(ok&&els.indexOf(e)<0) els.push(e);
    }
    for(i=0;i<els.length;i++){
      var el=els[i];
      markChain(el.parentElement,'aot-keep');
      if(!el.getAttribute('data-aot-sw')){
        el.setAttribute('data-aot-sw','1'); el.setAttribute('data-aot-css',el.style.cssText||'');
        el.classList.add('aot-sw');
        reveal(el);
        if(sizes) sizes.observe(el);
      }
    }
    S.sw=els;
    // Restyled only when the server in use is marked in a way the restyle keeps: a site with a
    // marker of its own would lose it, and keeps its own colours.
    for(i=0;i<els.length;i++)
      if(!els[i].classList.contains('aot-skin')&&els[i].querySelector('a.active,button.active,.active>a,.active>button')) els[i].classList.add('aot-skin');
    stack();
  }
  // One on another from the bottom, and the player gets exactly what is left over them.
  function stack(){
    var root=document.documentElement, off=0, i, h, n=S.sw.length;
    S.seen=[];
    set(root,'--aot-cap',Math.floor(window.innerHeight*Math.min(0.22,0.4/(n||1)))+'px');
    for(i=0;i<n;i++){
      set(S.sw[i],'bottom',off+'px');
      h=S.sw[i].getBoundingClientRect().height;
      S.seen.push(h>0);
      off+=Math.ceil(h);
    }
    set(root,'--aot-sw',off+'px');
  }
  // Only what changed: a write on every pass is work for nothing.
  function set(el,name,value){
    if(el.style.getPropertyValue(name)!==value) el.style.setProperty(name,value,name==='bottom'?'important':'');
  }
  function hideSiblings(){
    var keep=document.querySelectorAll('.aot-keep'),i,j,c,skip=/^(SCRIPT|STYLE|LINK|META|NOSCRIPT|TEMPLATE|HEAD|TITLE)$/;
    for(i=0;i<keep.length;i++){
      var k=keep[i].children;
      for(j=0;j<k.length;j++){ c=k[j];
        if(c.classList.contains('aot-keep')||c.classList.contains('aot-player')||c.classList.contains('aot-sw')||c.id==='aot-bar'||skip.test(c.tagName)) continue;
        c.setAttribute('data-aot-hide','1');
      }
    }
  }
  function killOverlays(player){
    var pr=player.getBoundingClientRect(), pa=pr.width*pr.height, l=player.querySelectorAll('div,a,section,span'),i,n=Math.min(l.length,400);
    for(i=0;i<n;i++){
      var e=l[i]; if(e.hasAttribute('data-aot-hide')||e.closest('.aot-sw')) continue;
      var cs=getComputedStyle(e), pos=cs.position; if(pos!=='absolute'&&pos!=='fixed') continue;
      var z=parseInt(cs.zIndex,10)||0, id=(e.id||'')+' '+(typeof e.className==='string'?e.className:'');
      if(pos==='absolute'&&z<100&&!/adang|adsco|popunder|popup|clickunder|hijack/i.test(id)) continue;
      var r=e.getBoundingClientRect(); if(r.width*r.height<0.8*pa) continue;
      if(/poster|play|load|ctrl|control|sug|ifplay|server|cover|spinner|pause|error|loader|cf-|turnstile/i.test(id)) continue;
      if(e.querySelector('iframe,video,button,input,svg,img,canvas')) continue;
      if((e.textContent||'').replace(/\s+/g,'').length>0) continue;
      var bg=cs.backgroundColor; if(!(parseFloat(cs.opacity)<0.05||bg==='transparent'||/rgba\(.*,\s*0\)$/.test(bg))) continue;
      e.setAttribute('data-aot-hide','1');
    }
    var f=player.querySelectorAll('iframe');
    for(i=0;i<f.length;i++){
      var ifr=f[i];
      if(ifr===S.media) continue;
      if(ifr.hasAttribute('data-src')||ifr.hasAttribute('data-lazy-src')||ifr.hasAttribute('data-lazyloaded')||(ifr.getAttribute('loading')||'').toLowerCase()==='lazy') continue;
      if(/^(blob:|javascript:|about:blank)/i.test(ifr.getAttribute('src')||'')) ifr.setAttribute('data-aot-hide','1');
    }
  }
  // A switcher must receive clicks: if some other layer sits on top of it
  // (ad shim, transparent hijack), hide that layer. Nodes are never moved.
  function unblockSwitchers(){
    var i;
    for(i=0;i<S.sw.length;i++){
      var n=0, el=S.sw[i], r=el.getBoundingClientRect();
      if(r.width<4||r.height<4) continue;
      var x=r.left+Math.min(r.width/2,40), y=r.top+r.height/2, top=document.elementFromPoint(x,y);
      while(top&&!el.contains(top)&&top!==el&&top!==document.body&&top!==document.documentElement&&n<5){
        if(S.player&&(S.player===top||S.player.contains(top)||top.contains(S.player))) break;
        if(top.contains(el)) break;
        top.setAttribute('data-aot-hide','1'); n++;
        top=document.elementFromPoint(x,y);
      }
    }
  }
  // A frame like that is an ad. A video is, most of the time, one played in pieces (hls.js).
  function usable(m){ return m.tagName==='VIDEO'||!/^(blob:|javascript:|about:blank)/i.test(m.getAttribute('src')||''); }
  function pickMedia(player){
    if(player.tagName==='IFRAME'||player.tagName==='VIDEO') return player;
    // The one already framed stays while it has a box; a server left behind is hidden or gone.
    var cur=S.media;
    if(cur&&cur!==player&&player.contains(cur)&&usable(cur)&&area(cur)>0) return cur;
    // One without a box counts when there is no other: some show it only after a press on the poster.
    var m=player.querySelectorAll('iframe,video'),best=null,ba=-1,i;
    for(i=0;i<m.length;i++){
      if(!usable(m[i])) continue;
      var a=area(m[i]); if(a>ba){ba=a;best=m[i];}
    }
    return best;
  }
  function apply(){
    var player=(S.player&&document.documentElement.contains(S.player))?S.player:findPlayer();
    if(!player) return false;
    var rifs=player.querySelectorAll('iframe'),ri;
    for(ri=0;ri<rifs.length;ri++){
      if(rifs[ri].hasAttribute('data-aot-hide')&&/^https?:/i.test(rifs[ri].getAttribute('src')||'')){
        rifs[ri].removeAttribute('data-aot-hide');
      }
    }
    if(player.hasAttribute&&player.hasAttribute('data-aot-hide')&&/^https?:/i.test(player.getAttribute('src')||'')){
      player.removeAttribute('data-aot-hide');
    }
    if(!document.getElementById('aot-style')){
      var st=document.createElement('style'); st.id='aot-style'; st.textContent=css(); (document.head||document.documentElement).appendChild(st);
    }
    var bar=document.getElementById('aot-bar');
    if(!bar){ bar=document.createElement('div'); bar.id='aot-bar'; document.body.appendChild(bar); }
    // The next episode can come without a new page. Written only when it differs, or the
    // observer would see its own writing.
    var title=pickTitle(); if(bar.textContent!==title) bar.textContent=title;
    S.player=player;
    markChain(player.parentElement,'aot-keep');
    player.classList.add('aot-player');
    var media=pickMedia(player), w;
    var old=player.querySelectorAll('.aot-main,.aot-wrap'),oi;
    for(oi=0;oi<old.length;oi++){
      if(old[oi].classList.contains('aot-main')&&old[oi]!==media) old[oi].classList.remove('aot-main');
      if(old[oi].classList.contains('aot-wrap')&&!(media&&old[oi].contains(media))) old[oi].classList.remove('aot-wrap');
    }
    S.media=media;
    if(media&&media!==player){
      if(!media.classList.contains('aot-main')) media.classList.add('aot-main');
      // A 16:9 box between the player and the video (Gogoanime) is taller than a wide window, and
      // the server bar covered the controls and subtitles: size the video by the player instead.
      for(w=media.parentElement;w&&w!==player;w=w.parentElement) if(!w.classList.contains('aot-wrap')) w.classList.add('aot-wrap');
    }
    dockSwitchers(player);
    hideSiblings();
    killOverlays(player);
    unblockSwitchers();
    return true;
  }

  var found=findPlayer();
  if(!found) return 'noplayer';
  S.player=found;
  if(W.ResizeObserver) sizes=new ResizeObserver(function(){ stack(); });
  apply();
  var pr=found.getBoundingClientRect();
  if(!(pr.width>=Math.min(150,window.innerWidth*0.4))){ undo(); return 'noplayer'; }
  if(W.__aotUnveil) W.__aotUnveil();

  var pending=0, misses=0, mo=null;
  mo=new MutationObserver(function(){
    if(pending) return;
    pending=setTimeout(function(){
      pending=0;
      try{
        if(apply()) misses=0;
        else if(++misses>=10){
          W.__aotClean.undo();
          S.player=null;
        }
      }catch(e){}
    },400);
  });
  mo.observe(document.documentElement,{childList:true,subtree:true});
  // Some players (Gogoanime) put their iframe in fullscreen on load, which
  // hides the title bar and the window's close button. Undo a fullscreen that
  // happens before the viewer touched anything; a click inside the player
  // iframe blurs this window, so the viewer's own fullscreen button still works.
  var t0=Date.now(), touched=!document.hasFocus()||!!(document.activeElement&&document.activeElement.tagName==='IFRAME');
  function touch(){ touched=true; }
  function noAutoFs(){
    if(document.fullscreenElement&&!touched&&Date.now()-t0<15000&&document.exitFullscreen){
      try{ document.exitFullscreen(); }catch(e){}
    }
  }
  on(document,'pointerdown',touch,true);
  on(document,'keydown',touch,true);
  on(W,'blur',touch);
  on(document,'fullscreenchange',noAutoFs);
  noAutoFs();
  on(W,'resize',function(){ for(var i=0;i<S.sw.length;i++) if(S.seen[i]) reveal(S.sw[i]); stack(); });
  // watch_progress.js reports a playing video every 2 s. Any frame can send it: all it does is dim.
  var idle=0;
  on(W,'message',function(e){
    var m=e.data;
    if(!m||m.aot!=='video'||m.ask) return;
    document.documentElement.classList.add('aot-playing');
    clearTimeout(idle);
    idle=setTimeout(function(){ document.documentElement.classList.remove('aot-playing'); },5000);
  });
  offs.push(function(){ clearTimeout(idle); });
  W.__aotClean={apply:apply,undo:function(){if(mo) mo.disconnect();undo();W.__aotClean=null;}};
  return 'ok';
}catch(err){
  try{ if(window.__aotClean) window.__aotClean.undo(); else if(undoRef) undoRef(); }catch(e2){}
  return 'error';
}
}
