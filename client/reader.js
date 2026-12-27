"use strict";
const $ = id => document.getElementById(id);
const icons = {
  panel:"M4 4h16a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1Z M9 4v16",
  filters:"M4 6h3m4 0h9M4 12h10m4 0h2M4 18h5m4 0h7M7 4v4h4V4ZM14 10v4h4v-4ZM9 16v4h4v-4Z",
  sort:"M6 4v16m-3-3 3 3 3-3M11 6h10m-10 5h7m-7 5h4",
  info:"M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 11v5M12 8h.01",
  more:"M5 11.7h.1v.6H5ZM12 11.7h.1v.6H12ZM19 11.7h.1v.6H19Z",
  copy:"M8 8h12v13H8zM15 8V3H3v13h5",
  close:"M6 6l12 12M6 18 18 6", swap:"m8 9 4-4 4 4m-8 6 4 4 4-4",
  left:"m15 6-6 6 6 6", right:"m9 6 6 6-6 6",
  book:"M12 6Q8 3 2 5v14q6-2 10 1 4-3 10-1V5q-6-2-10 1Zm0 0v14",
  scan:"M3 8V4h4m10 0h4v4m0 8v4h-4M7 20H3v-4M8 8h8m-8 4h8m-8 4h5",
  search:"M18 10.6a7.4 7.4 0 1 1-14.8 0 7.4 7.4 0 0 1 14.8 0ZM16 16l5 5",
  pin:"M6 4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v17l-6-4.4L6 21Z",
  focus:"M8 4H4v4m12-4h4v4M4 16v4h4m8 0h4v-4",
  link:"M9 14l6-6M8 9l3-3a5 5 0 1 1 7 7l-3 3M9 8l-3 3a5 5 0 1 0 7 7l3-3"
};
function icon(name) {
  const ns = "http://www.w3.org/2000/svg", svg = document.createElementNS(ns,"svg");
  const path = document.createElementNS(ns,"path");
  for (const [k,v] of Object.entries({viewBox:"0 0 24 24",fill:"none",stroke:"currentColor",
        "stroke-width":"1.7","stroke-linejoin":"round","stroke-linecap":"round","aria-hidden":"true"})) svg.setAttribute(k,v);
  path.setAttribute("d",icons[name]); svg.append(path); return svg;
}
document.querySelectorAll("[data-icon]").forEach(el=>el.prepend(icon(el.dataset.icon)));
const el = (tag, cls, text) => {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined) node.textContent = text;
  return node;
};
function button(label, click) {
  const b = el("button", "", label);
  b.onclick = click;
  return b;
}
function load(key, fallback) {
  try { return JSON.parse(localStorage.getItem("nou:"+key)) ?? fallback; } catch { return fallback; }
}
function save(key, value) {
  try { localStorage.setItem("nou:"+key, JSON.stringify(value)); } catch { /* private window */ }
}
let toastTimer;
function toast(message) {
  $("toast").textContent = message; $("toast").hidden = false;
  clearTimeout(toastTimer); toastTimer = setTimeout(()=>$("toast").hidden=true,2400);
}
const mobile = matchMedia("(max-width:900px)");
const vp = $("viewport"), paper = $("paper");
let books, book, bookIndex, sections, sectionMap, pages, blocks, saved, at, rendered, dimensions;
let requestNumber=0;
let mode = "text", query = "", pendingFrame = 0, pendingCitation = null;
const authors = credits => (credits||[]).filter(c=>c.role==="author").map(c=>c.name).join(" & ");
const imageURL = key => "/book/"+bookIndex+"/"+encodeURIComponent(key);
const pressed = (id, yes) => $(id).setAttribute("aria-pressed", String(yes));
const settings = load("settings",{face:"serif",font:21,leading:1.65,width:680,theme:"paper"});
const palettes = {
  paper:["#faf8f2","#242620","#225648","#142724"],
  light:["#ffffff","#202523","#225648","#142724"],
  night:["#17211f","#e2e1d8","#a4cfbd","#0e1917"],
  material:["#121212","#e6e1e5","#bb86fc","#1e1e1e"]
};
settings.colors ||= {};
settings.browser ||= "default";
const swatches=["cPage","cInk","cAccent","cRail"];
function luminance(hex) {
  const channels=hex.match(/[0-9a-f]{2}/ig).map(x=>parseInt(x,16)/255);
  const [r,g,b]=channels.map(c=>c<=.04045?c/12.92:Math.pow((c+.055)/1.055,2.4));
  return .2126*r+.7152*g+.0722*b;
}
function foreground(background) {return luminance(background)>.18?"#16201e":"#f6f1df";}
function applyColors() {
  const root=document.documentElement;
  const chosen=settings.colors[settings.theme]||palettes[settings.theme];
  const [page,ink,accent,rail]=chosen;
  const custom=!!settings.colors[settings.theme]||settings.theme==="material";
  const props={page,ink,active:accent,rail};
  const mix=(a,n,b)=>"color-mix(in srgb, "+a+" "+n+"%, "+b+")";
  if(custom) {
    const font=foreground(rail);
    Object.assign(props,{muted:mix(ink,70,page),rule:mix(ink,17,page),soft:mix(ink,8,page),accent,
      "rail-ink":font,"nav-ink":mix(font,86,rail),hint:mix(font,71,rail),line:mix(font,15,rail),
      gold:mix(font,64,accent)});
  }
  for (const key of ["page","ink","active","rail","muted","rule","soft","accent","rail-ink","nav-ink","hint","line","gold"])
    root.style.setProperty("--"+key,props[key]||"");
  root.style.colorScheme=luminance(page)<.18?"dark":"light";
  for (const [index,id] of swatches.entries()) $(id).value=chosen[index];
  for (const button of $("themes").children) {
    const name=button.dataset.theme, preview=settings.colors[name]||palettes[name];
    button.style.setProperty("--sample-page",preview[0]);
    button.style.setProperty("--sample-ink",preview[1]);
    button.setAttribute("aria-pressed",name===settings.theme);
  }
  const [a,b]=[luminance(page),luminance(ink)].sort((x,y)=>x-y);
  const ratio=(b+.05)/(a+.05);
  $("contrast").textContent=(ratio<4.5?"Low contrast · ":"Contrast · ")+ratio.toFixed(1)+"∶1";
}
for (const id of swatches) $(id).oninput=()=>{
  settings.colors[settings.theme]=swatches.map(key=>$(key).value);settingsApply();
};
$("resetTheme").onclick=()=>{delete settings.colors[settings.theme];settingsApply();};
const baseFaces={serif:["Serif","var(--serif)"],sans:["Sans serif","var(--sans)"],mono:["Monospace","Consolas,monospace"]};
function faceInfo(name) {
  return Object.hasOwn(baseFaces,name)?baseFaces[name]:[name,JSON.stringify(name)+",var(--serif)"];
}
let systemFonts=[];
function renderFonts() {
  const q=$("fontSearch").value.trim().toLowerCase();
  const fragment=document.createDocumentFragment();
  for (const name of [...Object.keys(baseFaces),...systemFonts]) {
    const [title,css]=faceInfo(name);
    if (!title.toLowerCase().includes(q)) continue;
    const row=button(title,()=>{settings.face=name;settingsApply();$("fontDialog").close();});
    row.dataset.family=name;
    row.style.fontFamily=css;
    row.setAttribute("aria-pressed",String(name===settings.face));
    if (name===settings.face) row.append(el("small","","Selected"));
    fragment.append(row);
  }
  if (!fragment.childNodes.length) fragment.append(el("p","","No matching fonts."));
  $("fontList").replaceChildren(fragment);
}
$("face").onclick=async ()=>{
  $("fontSearch").value=""; $("fontDialog").showModal(); $("fontSearch").focus();
  if (!systemFonts.length) {
    try {systemFonts=await (await fetch("/fonts")).json();} catch {systemFonts=[];}
  }
  renderFonts();
  $("fontList").querySelector('[aria-pressed="true"]')?.scrollIntoView({block:"center"});
};
$("fontSearch").oninput=renderFonts;
function sidebar(show) {
  document.body.classList.toggle("closed", !show);
  pressed("panel",false);
  $("panel").setAttribute("aria-expanded",String(show));
  if (!mobile.matches) save("sidebar",show);
  if (show) follow();
}
function follow() {
  const nav = $("chapters"), active = nav.querySelector('[aria-current="true"]');
  if (!active || !nav.clientHeight) return;
  const top = active.getBoundingClientRect().top - nav.getBoundingClientRect().top;
  if (top < 0 || top + active.offsetHeight > nav.clientHeight)
    nav.scrollTop += top - nav.clientHeight / 3;
}
function tab(contents) {
  $("chapters").hidden = !contents; $("bookmarks").hidden = contents;
  pressed("contents",contents); pressed("saved",!contents);
  if (contents) follow();
}
function navItem(list, title, index, level=0) {
  const b = button("",()=>{
    if (mobile.matches) sidebar(false);
    if (pages[index].section.role==="contents") mode="text";
    go(index);
  });
  b.style.paddingLeft = (11 + Math.min(40,level*14))+"px";
  b.append(el("span","",title),el("small","",pages[index].label));
  list.append(b);
  return b;
}
function bookmarks() {
  const list = $("bookmarks"); list.replaceChildren();
  saved = saved.filter(i=>pages[i]).sort((a,b)=>a-b);
  if (!saved.length) list.append(el("p","","Use the bookmark icon to save a page here."));
  for (const index of saved) navItem(list,pages[index].section.title,index);
}
function fullLink(block) {
  if (!block || block.role==="figure" || block.role==="heading") return;
  return block.marks?.find(m=>m.role==="link" && m.quote.trim()===block.text?.trim())?.to;
}
function parse(data) {
  sections=[]; pages=[]; blocks=[];
  dimensions=data.dimensions;
  const nodes = new Map();
  sectionMap=nodes;
  let current, last;
  for (const r of data.records) {
    if (r.type === "edition") {
      if (r.id!==book.id || r.nou!=="0.1") throw Error("Unsupported Noumenon edition.");
    } else if (r.type === "section") {
      const parent = nodes.get(r.parent);
      r.level = parent ? parent.level+1 : 0;
      r.lang ||= parent?.lang || book.lang;
      r.credits ||= parent?.credits || book.credits;
      r.title ||= r.role==="section" ? book.title : r.role[0].toUpperCase()+r.role.slice(1);
      r.start = pages.length;
      nodes.set(r.id,r); sections.push(r);
    } else if (r.type === "block") {
      const s = nodes.get(r.parent);
      if (!s) throw Error("A passage has no section.");
      if (!current || current.section!==s || r.source?.page!==current.source?.page ||
          (!r.source && current.blocks.length >= 14 && (!fullLink(r) || fullLink(r)!==fullLink(last)))) {
        current = {index:pages.length,section:s,source:r.source,blocks:[],label:r.source?.label||String(pages.length+1)};
        pages.push(current);
      }
      current.blocks.push(r); blocks.push(r); r.page=current.index;
      r.notes=[]; last=r;
    } else if (r.type === "note" && last?.id===r.target.block) {
      last.notes.push(r);
    } else throw Error("Invalid record in reading order.");
  }
  if (!pages.length) throw Error("No readable pages found.");
}
async function openBook(index) {
  const ticket=++requestNumber;
  const response = await fetch("/book/"+index);
  if (ticket!==requestNumber) return;
  if (!response.ok) throw Error("The edition could not be read. Run the format checker.");
  const data=await response.json();
  if (ticket!==requestNumber) return;
  cancelAnimationFrame(pendingFrame);pendingFrame=0;
  clearTimeout(searchTimer);
  bookIndex=index; book=books[index];
  parse(data);
  linkTrail.length=0;
  $("returnLink").hidden=true;
  save(book.id+":lastRead",Date.now());
  if (book.previous && !load(book.id+":position",null)) {
    const old=load(book.previous+":position",null);
    if (old?.total===pages.length && pages[old.index]) {
      save(book.id+":position",old);
      save(book.id+":bookmarks",load(book.previous+":bookmarks",[]));
    }
  }
  save("book",book.id);
  document.title=book.title+" · Logophage";
  $("bookTitle").textContent=book.title; $("author").textContent=authors(book.credits);
  $("runningTitle").textContent=book.title;
  $("cover").hidden=!book.cover;
  if (book.cover) $("cover").src=imageURL(book.cover);
  $("chapters").replaceChildren();
  for (const section of sections) {
    if (pages[section.start]) section.link=navItem($("chapters"),section.title,section.start,section.level);
  }
  saved = load(book.id+":bookmarks",[]);
  bookmarks(); tab(true);
  $("progress").max = Math.max(1,pages.length-1);
  $("progress").disabled = pages.length<2;
  $("view").style.visibility=pages.some(p=>p.source)?"visible":"hidden";
  $("query").value=""; query="";
  const state = load(book.id+":position",{});
  mode = state.mode==="scan" ? "scan" : "text";
  rendered=null; at=-1;
  const start=blocks.find(b=>b.id===book.start)?.page || 0;
  go(pages[state.index] ? state.index : start, state.offset || 0);
  follow();
}
const linkTrail=[];
function sectionLink(to) {
  const dest=sectionMap.get(to);
  const a=el("a","internal");
  a.href="#"+to;
  a.dataset.to=to;
  a.title=dest.title+" · "+pages[dest.start].label;
  return a;
}
paper.addEventListener("click",event=>{
  const a=event.target.closest("a.internal");
  if (!a) return;
  event.preventDefault();
  if (!getSelection().isCollapsed && getSelection().containsNode(a,true)) return;
  const dest=sectionMap.get(a.dataset.to);
  if (!dest) return;
  linkTrail.push({index:at,y:vp.scrollTop-offset(at),to:a.dataset.to});
  if (linkTrail.length>50) linkTrail.shift();
  $("returnLink").hidden=false;
  setMode("text",dest.start);
  vp.focus({preventScroll:true});
});
function returnToLink() {
  const entry=linkTrail.pop();
  if (!entry) return;
  $("returnLink").hidden=!linkTrail.length;
  mode="text";go(entry.index,entry.y);
  const origin=Array.from(paper.querySelectorAll("a.internal")).find(a=>a.dataset.to===entry.to);
  (origin||vp).focus({preventScroll:true});
}
$("returnLink").onclick=returnToLink;
function literalPattern(term,flags="iu") {
  return new RegExp(term.replace(/[.*+?^${}()|[\]\\]/g,"\\$&"),flags);
}
function annotated(node,b,inlineLinks=true) {
  const text=b.text||"";
  const ranges=(b.marks||[]).map(m=>{
    const start=text.indexOf((m.prefix||"")+m.quote+(m.suffix||""))+(m.prefix||"").length;
    return {...m,start,end:start+m.quote.length};
  });
  if (query) {
    // Search the original string. Lowercasing can change Unicode offsets.
    for (const match of text.matchAll(literalPattern(query,"giu")))
      ranges.push({role:"match",start:match.index,end:match.index+match[0].length});
  }
  const bounds=[...new Set([0,text.length,...ranges.flatMap(m=>[m.start,m.end])])].sort((a,b)=>a-b);
  ranges.sort((a,b)=>a.start-b.start);
  const spans=new Set();
  let link,previous,next=0;
  for (let i=1;i<bounds.length;i++) {
    const start=bounds[i-1];
    for (const span of spans) if (span.end<=start) spans.delete(span);
    while (next<ranges.length && ranges[next].start<=start) spans.add(ranges[next++]);
    let active;
    if(inlineLinks) for (const span of spans) if (span.role==="link") active=span;
    if (active!==previous) {
      link=active?sectionLink(active.to):null;
      if (link) node.append(link);
      previous=active;
    }
    let parent=link||node;
    for (const mark of spans) {
      if (mark.role==="speaker") {
        if (start===mark.start) node.append(el("span","speaker",mark.name));
        continue;
      }
      const tag={emphasis:"em",strong:"strong",code:"code",superscript:"sup",subscript:"sub",match:"mark"}[mark.role];
      if (tag) { const next=el(tag); parent.append(next); parent=next; }
    }
    parent.append(document.createTextNode(text.slice(start,bounds[i])));
  }
}
function renderBlock(b,drop) {
  const node=el("div","block "+b.role);
  if (b.lang) node.lang=b.lang;
  if (drop) node.classList.add("drop");
  if (b.text?.trim()==="*") node.classList.add("separator");
  if (b.speaker) node.append(el("span","speaker",b.speaker));
  const text=el("span"); text.dataset.block=b.id;
  annotated(text,b);
  if (b.role==="figure") {
    node.classList.add(b.size);
    const image=el("img"); image.loading="lazy"; image.alt=b.alt; image.decoding="async";
    const [w,h]=dimensions[b.asset];
    image.width=w; image.height=h;
    // Reserve the final footprint even before a lazy image starts decoding.
    image.style.width="min(100%, "+w+"px, "+(73*w/h)+"dvh)";
    image.style.aspectRatio=w+" / "+h;
    image.src=imageURL(b.asset);
    const enlarge=button("",()=>{
      if (b.source) setMode("scan",b.page);
      else {
        $("detailImage").src=image.src; $("detailImage").alt=b.alt;
        $("imageDialog").classList.remove("zoom");
        $("imageDialog").showModal();
        $("imageDetail").scrollTo(0,0);
      }
    });
    enlarge.className="enlarge";
    enlarge.title=b.source?"View printed page":"Enlarge illustration";
    enlarge.append(image);
    node.append(enlarge);
    if (b.text) {
      const details=el("details");
      const label=b.source?.status==="uncertain"?"Transcript · check scan":"Transcript";
      details.append(el("summary","",label),text); node.append(details);
    }
  } else node.append(text);
  return node;
}
function contentsRow(leaf,b,target) {
  let row=leaf.lastElementChild;
  if (!row?.classList.contains("contents-row") || row.dataset.to!==target) {
    row=sectionLink(target);
    row.classList.add("contents-row");
    const dest=sectionMap.get(target);
    row.append(el("span","entry-label"),el("span","leader"),el("small","entry-page",pages[dest.start].label));
    leaf.append(row);
  }
  const label=row.firstElementChild;
  if (label.childNodes.length) label.append(" ");
  const text=el("span");text.dataset.block=b.id;
  if(b.lang)text.lang=b.lang;
  annotated(text,b,false);
  label.append(text);
}
function render(index) {
  const section=pages[index].section;
  let first=index,last=index;
  while (first>0 && pages[first-1].section===section) first--;
  while (last+1<pages.length && pages[last+1].section===section) last++;
  const chunk=document.createDocumentFragment();
  const opening=pages[first].blocks[0];
  const showTitle=opening.role!=="figure";
  if (showTitle) {
    const header=el("header","article-head");
    const plain=s=>s.toLowerCase().replace(/[^\p{L}\p{N}]/gu,"");
    const titlePage=plain(section.title)===plain(book.title) && opening.role==="heading";
    const role=titlePage?"Title page":section.role.replaceAll("-"," ");
    const h=el("h1");
    if (opening.role==="heading") {h.dataset.block=opening.id; annotated(h,opening);}
    else h.textContent=section.title;
    if (!plain(h.textContent).startsWith(plain(role))) header.append(el("div","kicker",role));
    header.append(h);
    const credit=authors(section.credits || book.credits);
    if (credit && !titlePage) header.append(el("div","byline",credit));
    chunk.append(header);
  }
  let drop=true;
  const leaves=[];
  for (let i=first;i<=last;i++) {
    const p=pages[i];
    const leaf=el("section","leaf"); leaves.push(leaf);
    if (p.source && p.label.length<7) {
      const number=button(p.label,()=>setMode("scan",i));
      number.className="folio"; number.title="View printed page "+p.label; leaf.append(number);
    }
    for (const b of p.blocks) {
      if (!(b===opening && b.role==="heading" && showTitle)) {
        const target=fullLink(b);
        if (target) contentsRow(leaf,b,target);
        else leaf.append(renderBlock(b,drop && b.role==="paragraph" && b.text?.length>100));
        drop=false;
      }
      for (const note of b.notes) {
        const details=el("details");
        details.append(el("summary","",note.role+" · "+note.target.quote),el("span","",note.text));
        leaf.append(details);
      }
    }
    chunk.append(leaf);
  }
  const end=el("div","chapter-end");
  if (pages[last+1]) {
    const next=button("",()=>go(last+1));
    next.append(el("span","",pages[last+1].section.title),icon("right")); end.append(next);
  } else end.append(el("span","","End of book"));
  chunk.append(end);
  paper.style.paddingBottom="";
  paper.replaceChildren(chunk);paper.lang=section.lang;
  rendered={section,first,last,leaves};
}

function offset(index) {
  if (index===rendered.first) return 0;
  return Math.max(0,rendered.leaves[index-rendered.first].offsetTop-28);
}
function remember() {
  if (!pages?.[at]) return;
  const y=mode==="text" && rendered ? vp.scrollTop-offset(at) : 0;
  const total=pages.length;
  let finished=at===total-1, percent=Math.round((at+1)*100/total);
  if (finished && mode==="text") {
    const height=paper.lastElementChild.offsetTop-offset(at);
    const visible=y+vp.clientHeight;
    finished=height<=visible+1;
    if (!finished) percent=Math.round((at+visible/height)*100/total);
  }
  percent=finished?100:Math.max(1,Math.min(99,percent));
  $("percent").textContent=percent+"%";
  save(book.id+":position",{index:at,mode,offset:y,total,percent,finished});
}
function display(index) {
  const former=pages[at]?.section;
  const p=pages[index]; at=index;
  pressed("pin", saved.includes(index));
  $("pin").title=saved.includes(index)?"Remove bookmark":"Bookmark page";
  $("back").disabled=index===0; $("forward").disabled=index===pages.length-1;
  $("progress").value=index;
  $("progress").style.setProperty("--pos",(pages.length>1?index/(pages.length-1)*100:100)+"%");
  $("where").textContent=p.label.length>8?p.label:"Page "+p.label;
  $("chapterTitle").textContent=p.section.title;
  $("scanButton").disabled=!p.source;
  $("scanButton").title=p.source?.status==="uncertain"?"Check the uncertain transcript against the scan":"View printed page";
  if (former!==p.section) {
    former?.link?.removeAttribute("aria-current");
    p.section.link?.setAttribute("aria-current","true");
    follow();
  }
}
function go(index,y=0) {
  if (!pages[index]) return;
  cancelAnimationFrame(pendingFrame);
  pendingFrame=0;
  $("selection").hidden=true;
  const page=pages[index];
  if (!page.source) mode="text";
  const scan=mode==="scan";
  $("scan").hidden=!scan; paper.hidden=scan;
  pressed("scanButton",scan);pressed("textButton",!scan);
  if (scan) {
    $("scan").classList.remove("zoom");
    $("facsimile").src=imageURL(page.source.asset);
    $("facsimile").alt="Scanned page "+page.label;
    vp.scrollTop=0;
  } else {
    if (!rendered || index<rendered.first || index>rendered.last) render(index);
    const top=offset(index);
    // Even the last short page needs room to align with the viewport.
    const height=paper.offsetHeight-(parseFloat(paper.style.paddingBottom)||0);
    paper.style.paddingBottom=Math.max(0,offset(rendered.last)+vp.clientHeight-height)+"px";
    vp.scrollTop=top+y;
  }
  display(index);remember();
}
function setMode(newMode,index=at) {
  mode=newMode;
  go(index);
}
function scrollState() {
  pendingFrame=0;
  if (!rendered || mode!=="text" || !$("library").hidden) return;
  let i=rendered.first, end=rendered.last;
  const top=vp.scrollTop+1;
  while (i<end) {
    const mid=Math.ceil((i+end)/2);
    if(offset(mid)<=top) i=mid;
    else end=mid-1;
  }
  if (i!==at) display(i);
  remember();
}
vp.addEventListener("scroll",()=>{
  if (!pendingFrame && mode==="text") pendingFrame=requestAnimationFrame(scrollState);
},{passive:true});
function settingsApply() {
  const root=document.documentElement;
  root.dataset.theme=settings.theme;
  const [family,css]=faceInfo(settings.face);
  root.style.setProperty("--body-face",css);
  $("face").replaceChildren(icon("swap"),document.createTextNode(family));
  $("face").style.fontFamily=css;
  for (const k of ["font","width","leading"]) {
    const value=settings[k]+(k==="leading"?"":"px");
    root.style.setProperty("--"+k,value); $(k).value=settings[k]; $(k+"Value").value=value;
  }
  applyColors();
  save("settings",settings);
}
for (const k of ["font","width","leading"]) {
  $(k).oninput=()=>{ settings[k]=Number($(k).value);settingsApply(); };
}
for (const b of $("themes").children) b.onclick=()=>{settings.theme=b.dataset.theme;settingsApply();};
function focusMode() {
  const active=document.body.classList.toggle("immersive");
  pressed("focus",active);
  if (active && mobile.matches) sidebar(false);
}
$("focus").onclick=focusMode;
$("panel").onclick=()=>sidebar(document.body.classList.contains("closed"));
$("shade").onclick=$("closeShelf").onclick=()=>sidebar(false);
mobile.onchange=()=>sidebar(!mobile.matches && load("sidebar",true));
$("textButton").onclick=()=>setMode("text");
$("scanButton").onclick=()=>setMode("scan");
$("back").onclick=()=>go(at-1);
$("forward").onclick=()=>go(at+1);
$("progress").oninput=e=>go(Number(e.target.value));
$("contents").onclick=()=>tab(true);
$("saved").onclick=()=>tab(false);
$("typeButton").onclick=()=>$("settings").showModal();
$("facsimile").onclick=()=>{$("scan").classList.toggle("zoom");vp.scrollTop=0;};
$("detailImage").onclick=()=>$("imageDialog").classList.toggle("zoom");
$("pin").onclick=()=>{
  saved=saved.includes(at)?saved.filter(i=>i!==at):[...saved,at];
  bookmarks();save(book.id+":bookmarks",saved);pressed("pin",saved.includes(at));
  $("pin").title=saved.includes(at)?"Remove bookmark":"Bookmark page";
  toast(saved.includes(at)?"Bookmark added":"Bookmark removed");
};
for (const dialog of document.querySelectorAll("dialog")) {
  dialog.querySelector("header button").onclick=()=>dialog.close();
  dialog.addEventListener("click",e=>{
    if (e.target!==dialog) return;
    const r=dialog.getBoundingClientRect();
    if (e.clientX<r.left || e.clientX>r.right || e.clientY<r.top || e.clientY>r.bottom) dialog.close();
  });
}
$("where").onclick=()=>{
  $("pageField").value=pages[at].label;
  $("jumpHint").textContent="File page "+(at+1)+" of "+pages.length;
  $("jumpDialog").showModal();$("pageField").select();
};
$("jump").onsubmit=e=>{
  e.preventDefault();
  const field=$("pageField").value.toLowerCase().trim();
  const i=field.startsWith("#")?Number(field.slice(1))-1:pages.findIndex(p=>p.label.toLowerCase()===field);
  if (!pages[i]) { $("jumpHint").textContent="That page isn’t in this edition."; return; }
  $("jumpDialog").close();go(i);
};
function showSearch() {
  $("searchDialog").showModal();
  $("query").focus();$("query").select();
  search();
}
function search() {
  const term=$("query").value.trim(), results=$("results");
  results.replaceChildren();
  if (!term) {
    $("resultSummary").textContent="Enter a word or phrase.";
    return;
  }
  let count=0;
  const pattern=literalPattern(term);
  for (const b of blocks) {
    const text=b.text||"";
    const pos=text.search(pattern);
    if (pos<0) continue;
    if (++count>80) continue;
    const p=pages[b.page];
    const item=button("",()=>{
      $("searchDialog").close();query=term;rendered=null;
      setMode("text",b.page);
      const node=Array.from(paper.querySelectorAll("[data-block]")).find(n=>n.dataset.block===b.id);
      if (node?.closest("details")) node.closest("details").open=true;
      node?.querySelector("mark")?.scrollIntoView({block:"center"});
    });
    item.append(el("small","",p.section.title+" · "+p.label));
    const snippet=el("span");
    snippet.append((pos>55?"…":"")+text.slice(Math.max(0,pos-55),pos),el("mark","",text.slice(pos,pos+term.length)),
      text.slice(pos+term.length,pos+term.length+75)+(text.length>pos+term.length+75?"…":""));
    item.append(snippet);results.append(item);
  }
  $("resultSummary").textContent=(count>80?"First 80 of ":"")+count+" matching passage"+(count===1?"":"s");
}
let searchTimer;
$("query").oninput=()=>{ clearTimeout(searchTimer);searchTimer=setTimeout(search,120); };
$("searchButton").onclick=showSearch;

let selectedText="";
function onSelection() {
  const s=getSelection();
  $("selection").hidden=true;pendingCitation=null;selectedText="";
  if (!s.rangeCount || s.isCollapsed) return;
  const range=s.getRangeAt(0);
  const node=range.commonAncestorContainer;
  if (!paper.contains(node) || !$("library").hidden || document.querySelector("dialog[open]")) return;
  selectedText=s.toString();
  if (!selectedText.trim()) return;
  const box=range.getBoundingClientRect();
  const tools=$("selection");
  tools.hidden=false;
  $("google").disabled=Array.from(selectedText).length>2048;
  $("google").title=$("google").disabled?"Select up to 2,048 characters":"Send this exact phrase to Google";
  $("copy").hidden=true;
  const position=()=>{
    const top=box.top>=54?box.top-52:Math.min(innerHeight-54,box.bottom+4);
    tools.style.top=Math.max(6,top)+"px";
    tools.style.left=Math.max(6,Math.min(innerWidth-tools.offsetWidth-6,box.left+box.width/2-tools.offsetWidth/2))+"px";
  };
  position();
  const field=(node.nodeType===1?node:node.parentElement)?.closest("[data-block]");
  if (!field || !paper.contains(field)) return;
  const b=blocks.find(b=>b.id===field.dataset.block);
  if (!b?.text) return;
  const frag=document.createRange();
  frag.selectNodeContents(field); frag.setEnd(range.startContainer,range.startOffset);
  function plain(r) {
    const clone=r.cloneContents(); clone.querySelectorAll(".speaker").forEach(n=>n.remove());
    return clone.textContent;
  }
  const start=plain(frag).length,quote=plain(range);
  if (!quote.trim() || !b.text.startsWith(quote,start)) return;
  const citation={edition:book.id,block:b.id,quote};
  for(let n=6;b.text.indexOf(quote)!==b.text.lastIndexOf(quote);n*=2) {
    const prefix=Array.from(b.text.slice(0,start)).slice(-n).join("");
    const suffix=Array.from(b.text.slice(start+quote.length)).slice(0,n).join("");
    const once=str=>b.text.indexOf(str)===b.text.lastIndexOf(str);
    if (once(prefix+quote)){citation.prefix=prefix;break;}
    if (once(quote+suffix)){citation.suffix=suffix;break;}
    if (once(prefix+quote+suffix)){citation.prefix=prefix;citation.suffix=suffix;break;}
  }
  pendingCitation=citation;
  $("copy").hidden=false;
  position();
}
document.addEventListener("selectionchange",onSelection);
vp.addEventListener("scroll",()=>{$("selection").hidden=true;},{passive:true});
$("selection").onmousedown=e=>e.preventDefault();
$("google").onclick=async ()=>{
  if (!selectedText) return;
  try {
    const response=await fetch("/search",{method:"POST",headers:{"Content-Type":"application/json"},
      body:JSON.stringify({browser:settings.browser,text:selectedText})});
    if (!response.ok) throw Error("browser");
    $("selection").hidden=true;
  } catch {toast("Could not open the browser. Check Reading settings.");}
};
$("browser").onchange=()=>{settings.browser=$("browser").value;save("settings",settings);};
async function browserOptions() {
  const list=await (await fetch("/browsers")).json();
  $("browser").replaceChildren(...list.map(b=>new Option(b.label,b.id)));
  if (!list.some(b=>b.id===settings.browser)) settings.browser="default";
  $("browser").value=settings.browser;
}
$("copy").onclick=async ()=>{
  if (!pendingCitation) return;
  const text=JSON.stringify(pendingCitation);
  try { await navigator.clipboard.writeText(text);toast("Citation copied"); }
  catch { window.prompt("Copy this citation",text); }
  getSelection().removeAllRanges();
};
document.addEventListener("keydown",e=>{
  if (!$("library").hidden) return;
  if (!book || document.querySelector("dialog[open]")) return;
  if (e.altKey && e.key==="ArrowLeft" && linkTrail.length) {e.preventDefault();returnToLink();return;}
  if ((e.ctrlKey||e.metaKey) && e.key.toLowerCase()==="f"){e.preventDefault();showSearch();return;}
  if (e.ctrlKey || e.altKey || e.metaKey || /INPUT|SELECT/.test(e.target.tagName)) return;
  if (e.key==="ArrowRight" || e.key==="ArrowLeft") {
    e.preventDefault();go(at+(e.key==="ArrowRight"?1:-1));
  } else if (e.key==="f") focusMode();
  else if (e.key==="Escape") {
    if (document.body.classList.contains("immersive")) focusMode();
    else if (mobile.matches && !document.body.classList.contains("closed")) sidebar(false);
    else if (mode==="scan") setMode("text");
    else if (query) {query="";rendered=null;go(at);}
  } else if (e.key==="PageDown" || e.key==="PageUp" || (e.code==="Space" && e.target.tagName!=="BUTTON")) {
    e.preventDefault();
    const down=e.key!=="PageUp"&&!e.shiftKey;
    if (mode==="scan" || (down?vp.scrollTop+vp.clientHeight>=vp.scrollHeight-1:vp.scrollTop<1)) {
      go(at+(down?1:-1));
    } else vp.scrollBy(0,(down?1:-1)*vp.clientHeight*.86);
  }
});
function failure(error) {
  paper.replaceChildren(el("h1","","Logophage"), el("p","",error.message));
}
async function start() {
  settingsApply();
  browserOptions().catch(()=>{settings.browser="default";});
  sidebar(!mobile.matches && load("sidebar",true));
  books=await (await fetch("/library")).json();
  setInterval(()=>fetch("/alive").catch(()=>{}),60000);
  if (!books.length) {
    showLibrary(true);
    $("empty").textContent="Put a validated .nou edition in books/ and reopen Logophage.";
    return;
  }
  const preferred=load("book","");
  for (const ed of books) {
    if (!ed.history) continue;
    ed.previous=ed.history.includes(preferred)?preferred:ed.history.find(id=>load(id+":position",null));
    delete ed.history;
  }
  const index=books.findIndex(b=>b.id===preferred || b.previous===preferred);
  if (index<0 && books.length>1) showLibrary(true);
  else await openBook(Math.max(0,index)).catch(error=>{showLibrary(true);toast(error.message);});
}
document.addEventListener("DOMContentLoaded",()=>start().catch(failure),{once:true});
