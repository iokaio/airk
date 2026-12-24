// SPDX-License-Identifier: Apache-2.0
const patterns = require('./visible-text.json');

const END = String.raw`(?=$|[\s<>"'\x60),;]|[.!?](?=$|\s))`;

/** `own` are the folders that the capture made itself. Exactly these may be shown, and nothing below them. */
function assertPublicText(text, forbidden, surface, own = []) {
    const normalize = value => value.toLowerCase().replaceAll('\\', '/');
    const visible = normalize(text);
    const local = visible.replace(/\/{2,}/g, run => run.slice(0, 2));
    const made = own.map(path => normalize(path).replace(/[.*+?^${}()|[\]]/g, '\\$&') + END);
    const withoutFixture = local.replace(new RegExp([patterns.fixturePath, ...made].join('|'), 'gim'), '');
    if (forbidden.some(value => visible.includes(normalize(value))) ||
        new RegExp(patterns.localPath, 'im').test(withoutFixture)) {
        throw Error(surface + ' shows another catalog entry or a local path. Capture refused.');
    }
}

// The browser and editor pass this self-contained function into their capture targets.
function captureText() {
    const {clientWidth: width, clientHeight: height} = document.documentElement;
    const viewport = {left: 0, top: 0, right: width, bottom: height};
    const range = document.createRange();
    const text = [];
    const textInputs = new Set(['text', 'search', 'url', 'tel', 'email', 'number', 'button', 'submit', 'reset']);

    function intersects(rect, clip) {
        return Math.min(rect.right, clip.right) > Math.max(rect.left, clip.left) &&
            Math.min(rect.bottom, clip.bottom) > Math.max(rect.top, clip.top);
    }

    function clippingBox(element, style, clip) {
        if (style.display === 'contents' || style.display === 'inline' ||
            style.overflowX === 'visible' && style.overflowY === 'visible') return clip;
        const box = element.getBoundingClientRect();
        const left = box.left + element.clientLeft;
        const top = box.top + element.clientTop;
        return {
            left: style.overflowX === 'visible' ? clip.left : Math.max(clip.left, left),
            right: style.overflowX === 'visible' ? clip.right : Math.min(clip.right, left + element.clientWidth),
            top: style.overflowY === 'visible' ? clip.top : Math.max(clip.top, top),
            bottom: style.overflowY === 'visible' ? clip.bottom : Math.min(clip.bottom, top + element.clientHeight),
        };
    }

    function renderedText(node, clip, start, end) {
        range.setStart(node, start);
        range.setEnd(node, end);
        const boxes = [...range.getClientRects()].filter(box => box.width && box.height);
        if (!boxes.some(box => intersects(box, clip))) return '';
        if (end - start <= 1 || boxes.every(box => box.left >= clip.left && box.right <= clip.right &&
            box.top >= clip.top && box.bottom <= clip.bottom)) return node.data.slice(start, end);
        // Split only ranges that cross a clipping edge, including wrapped text.
        const middle = Math.floor((start + end) / 2);
        return renderedText(node, clip, start, middle) + renderedText(node, clip, middle, end);
    }

    function controlText(element, style, clip) {
        if (style.visibility !== 'visible' || ![...element.getClientRects()].some(box => intersects(box, clip))) return;
        if (element.tagName === 'SELECT') {
            if (element.multiple || element.size > 1) {
                const list = clippingBox(element, style, clip);
                for (const option of element.options) {
                    if ([...option.getClientRects()].some(box => intersects(box, list))) text.push('\n', option.label, '\n');
                }
            } else {
                text.push('\n', element.selectedOptions[0]?.label ?? '', '\n');
            }
        } else if (element.tagName === 'TEXTAREA' || textInputs.has(element.type)) {
            text.push('\n', element.matches(':placeholder-shown') ? element.placeholder : element.value, '\n');
        }
    }

    function visit(element, clip) {
        const style = getComputedStyle(element);
        if (style.display === 'none' || style.opacity === '0' || style.contentVisibility === 'hidden' ||
            style.clipPath === 'inset(50%)') return;
        const {tagName} = element;
        if (tagName === 'INPUT' || tagName === 'TEXTAREA' || tagName === 'SELECT') {
            controlText(element, style, clip);
            return;
        }
        const content = clippingBox(element, style, clip);
        if (content.right <= content.left || content.bottom <= content.top) return;
        if (tagName === 'DETAILS' && !element.open) {
            const summary = [...element.children].find(child => child.tagName === 'SUMMARY');
            if (summary) visit(summary, content);
            return;
        }
        const breaksLine = tagName === 'BR' || style.display !== 'contents' && !style.display.startsWith('inline');
        if (breaksLine) text.push('\n');
        for (const child of element.childNodes) {
            if (child.nodeType === Node.ELEMENT_NODE) visit(child, content);
            if (child.nodeType === Node.TEXT_NODE && style.visibility === 'visible' && child.length) {
                text.push(renderedText(child, content, 0, child.length));
            }
        }
        if (breaksLine) text.push('\n');
    }

    visit(document.body, viewport);
    return text.join('');
}

module.exports = { assertPublicText, captureText };
