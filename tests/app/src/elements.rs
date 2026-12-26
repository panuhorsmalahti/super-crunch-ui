//! Generated from the element index of the HTML standard, obsolete ones included.
//! Every element gets a dynamic attribute, and those with content a reactive child.

use super_crunch_ui::*;

pub const COUNT: usize = 139;

pub fn all() -> View {
    let n = signal(0u32);
    let text = move || format!("/* {} */", n.get());
    view! {
        <section id="elements" data-count={COUNT}>
            <button id="bump" on:click={move |_| n.update(|n| *n += 1)}>"bump"</button>
            <div><area data-tag="area" title={n}/></div>
            <div><base data-tag="base" title={n}/></div>
            <div><br data-tag="br" title={n}/></div>
            <div><col data-tag="col" title={n}/></div>
            <div><embed data-tag="embed" title={n}/></div>
            <div><hr data-tag="hr" title={n}/></div>
            <div><img data-tag="img" title={n}/></div>
            <div><input data-tag="input" title={n}/></div>
            <div><link data-tag="link" title={n}/></div>
            <div><meta data-tag="meta" title={n}/></div>
            <div><source data-tag="source" title={n}/></div>
            <div><track data-tag="track" title={n}/></div>
            <div><wbr data-tag="wbr" title={n}/></div>
            <div><a data-tag="a" title={n}>{text}</a></div>
            <div><abbr data-tag="abbr" title={n}>{text}</abbr></div>
            <div><address data-tag="address" title={n}>{text}</address></div>
            <div><article data-tag="article" title={n}>{text}</article></div>
            <div><aside data-tag="aside" title={n}>{text}</aside></div>
            <div><audio data-tag="audio" title={n}>{text}</audio></div>
            <div><b data-tag="b" title={n}>{text}</b></div>
            <div><bdi data-tag="bdi" title={n}>{text}</bdi></div>
            <div><bdo data-tag="bdo" title={n}>{text}</bdo></div>
            <div><blockquote data-tag="blockquote" title={n}>{text}</blockquote></div>
            <div><body data-tag="body" title={n}>{text}</body></div>
            <div><button data-tag="button" title={n}>{text}</button></div>
            <div><canvas data-tag="canvas" title={n}>{text}</canvas></div>
            <div><caption data-tag="caption" title={n}>{text}</caption></div>
            <div><cite data-tag="cite" title={n}>{text}</cite></div>
            <div><code data-tag="code" title={n}>{text}</code></div>
            <div><colgroup data-tag="colgroup" title={n}>{text}</colgroup></div>
            <div><data data-tag="data" title={n}>{text}</data></div>
            <div><datalist data-tag="datalist" title={n}>{text}</datalist></div>
            <div><dd data-tag="dd" title={n}>{text}</dd></div>
            <div><del data-tag="del" title={n}>{text}</del></div>
            <div><details data-tag="details" title={n}>{text}</details></div>
            <div><dfn data-tag="dfn" title={n}>{text}</dfn></div>
            <div><dialog data-tag="dialog" title={n}>{text}</dialog></div>
            <div><div data-tag="div" title={n}>{text}</div></div>
            <div><dl data-tag="dl" title={n}>{text}</dl></div>
            <div><dt data-tag="dt" title={n}>{text}</dt></div>
            <div><em data-tag="em" title={n}>{text}</em></div>
            <div><fieldset data-tag="fieldset" title={n}>{text}</fieldset></div>
            <div><figcaption data-tag="figcaption" title={n}>{text}</figcaption></div>
            <div><figure data-tag="figure" title={n}>{text}</figure></div>
            <div><footer data-tag="footer" title={n}>{text}</footer></div>
            <div><form data-tag="form" title={n}>{text}</form></div>
            <div><h1 data-tag="h1" title={n}>{text}</h1></div>
            <div><h2 data-tag="h2" title={n}>{text}</h2></div>
            <div><h3 data-tag="h3" title={n}>{text}</h3></div>
            <div><h4 data-tag="h4" title={n}>{text}</h4></div>
            <div><h5 data-tag="h5" title={n}>{text}</h5></div>
            <div><h6 data-tag="h6" title={n}>{text}</h6></div>
            <div><head data-tag="head" title={n}>{text}</head></div>
            <div><header data-tag="header" title={n}>{text}</header></div>
            <div><hgroup data-tag="hgroup" title={n}>{text}</hgroup></div>
            <div><html data-tag="html" title={n}>{text}</html></div>
            <div><i data-tag="i" title={n}>{text}</i></div>
            <div><iframe data-tag="iframe" title={n}>{text}</iframe></div>
            <div><ins data-tag="ins" title={n}>{text}</ins></div>
            <div><kbd data-tag="kbd" title={n}>{text}</kbd></div>
            <div><label data-tag="label" title={n}>{text}</label></div>
            <div><legend data-tag="legend" title={n}>{text}</legend></div>
            <div><li data-tag="li" title={n}>{text}</li></div>
            <div><main data-tag="main" title={n}>{text}</main></div>
            <div><map data-tag="map" title={n}>{text}</map></div>
            <div><mark data-tag="mark" title={n}>{text}</mark></div>
            <div><menu data-tag="menu" title={n}>{text}</menu></div>
            <div><meter data-tag="meter" title={n}>{text}</meter></div>
            <div><nav data-tag="nav" title={n}>{text}</nav></div>
            <div><noscript data-tag="noscript" title={n}>{text}</noscript></div>
            <div><object data-tag="object" title={n}>{text}</object></div>
            <div><ol data-tag="ol" title={n}>{text}</ol></div>
            <div><optgroup data-tag="optgroup" title={n}>{text}</optgroup></div>
            <div><option data-tag="option" title={n}>{text}</option></div>
            <div><output data-tag="output" title={n}>{text}</output></div>
            <div><p data-tag="p" title={n}>{text}</p></div>
            <div><picture data-tag="picture" title={n}>{text}</picture></div>
            <div><pre data-tag="pre" title={n}>{text}</pre></div>
            <div><progress data-tag="progress" title={n}>{text}</progress></div>
            <div><q data-tag="q" title={n}>{text}</q></div>
            <div><rp data-tag="rp" title={n}>{text}</rp></div>
            <div><rt data-tag="rt" title={n}>{text}</rt></div>
            <div><ruby data-tag="ruby" title={n}>{text}</ruby></div>
            <div><s data-tag="s" title={n}>{text}</s></div>
            <div><samp data-tag="samp" title={n}>{text}</samp></div>
            <div><script data-tag="script" title={n}>{text}</script></div>
            <div><search data-tag="search" title={n}>{text}</search></div>
            <div><section data-tag="section" title={n}>{text}</section></div>
            <div><select data-tag="select" title={n}>{text}</select></div>
            <div><slot data-tag="slot" title={n}>{text}</slot></div>
            <div><small data-tag="small" title={n}>{text}</small></div>
            <div><span data-tag="span" title={n}>{text}</span></div>
            <div><strong data-tag="strong" title={n}>{text}</strong></div>
            <div><style data-tag="style" title={n}>{text}</style></div>
            <div><sub data-tag="sub" title={n}>{text}</sub></div>
            <div><summary data-tag="summary" title={n}>{text}</summary></div>
            <div><sup data-tag="sup" title={n}>{text}</sup></div>
            <div><table data-tag="table" title={n}>{text}</table></div>
            <div><tbody data-tag="tbody" title={n}>{text}</tbody></div>
            <div><td data-tag="td" title={n}>{text}</td></div>
            <div><template data-tag="template" title={n}>{text}</template></div>
            <div><textarea data-tag="textarea" title={n}>{text}</textarea></div>
            <div><tfoot data-tag="tfoot" title={n}>{text}</tfoot></div>
            <div><th data-tag="th" title={n}>{text}</th></div>
            <div><thead data-tag="thead" title={n}>{text}</thead></div>
            <div><time data-tag="time" title={n}>{text}</time></div>
            <div><title data-tag="title" title={n}>{text}</title></div>
            <div><tr data-tag="tr" title={n}>{text}</tr></div>
            <div><u data-tag="u" title={n}>{text}</u></div>
            <div><ul data-tag="ul" title={n}>{text}</ul></div>
            <div><var data-tag="var" title={n}>{text}</var></div>
            <div><video data-tag="video" title={n}>{text}</video></div>
            <div><acronym data-tag="acronym" title={n}>{text}</acronym></div>
            <div><applet data-tag="applet" title={n}>{text}</applet></div>
            <div><basefont data-tag="basefont" title={n}>{text}</basefont></div>
            <div><bgsound data-tag="bgsound" title={n}>{text}</bgsound></div>
            <div><big data-tag="big" title={n}>{text}</big></div>
            <div><center data-tag="center" title={n}>{text}</center></div>
            <div><dir data-tag="dir" title={n}>{text}</dir></div>
            <div><font data-tag="font" title={n}>{text}</font></div>
            <div><frame data-tag="frame" title={n}>{text}</frame></div>
            <div><frameset data-tag="frameset" title={n}>{text}</frameset></div>
            <div><image data-tag="image" title={n}>{text}</image></div>
            <div><keygen data-tag="keygen" title={n}>{text}</keygen></div>
            <div><listing data-tag="listing" title={n}>{text}</listing></div>
            <div><marquee data-tag="marquee" title={n}>{text}</marquee></div>
            <div><menuitem data-tag="menuitem" title={n}>{text}</menuitem></div>
            <div><multicol data-tag="multicol" title={n}>{text}</multicol></div>
            <div><nobr data-tag="nobr" title={n}>{text}</nobr></div>
            <div><noembed data-tag="noembed" title={n}>{text}</noembed></div>
            <div><noframes data-tag="noframes" title={n}>{text}</noframes></div>
            <div><param data-tag="param" title={n}>{text}</param></div>
            <div><plaintext data-tag="plaintext" title={n}>{text}</plaintext></div>
            <div><rb data-tag="rb" title={n}>{text}</rb></div>
            <div><rtc data-tag="rtc" title={n}>{text}</rtc></div>
            <div><spacer data-tag="spacer" title={n}>{text}</spacer></div>
            <div><strike data-tag="strike" title={n}>{text}</strike></div>
            <div><tt data-tag="tt" title={n}>{text}</tt></div>
            <div><xmp data-tag="xmp" title={n}>{text}</xmp></div>
            <my-element data-tag="my-element" title={n}>{text}</my-element>
            <svg viewBox="0 0 10 10" width="20">
                <defs><linearGradient id="grad"><stop offset="0" stop-color="red"/></linearGradient></defs>
                <g transform={move || format!("rotate({})", n.get())}>{shape(n)}</g>
                <title>"in svg"</title>
                <a href="#x"><text>{text}</text></a>
                <foreignObject width="5" height="5"><p title={n}>"html again"</p></foreignObject>
            </svg>
            <math><mfrac><mi>{n}</mi><mn>"2"</mn></mfrac></math>
        </section>
    }
}

/// A root element that only exists in SVG picks the right namespace by itself.
fn shape(n: Signal<u32>) -> View {
    view! { <circle cx="5" cy="5" r={n} fill="url(#grad)"/> }
}
