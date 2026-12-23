import { parseFrame } from './renderer.js';

const RETRY_MS = 2000;

export function analysisUrl(guildId, base) {
    const url = new URL(`guilds/${guildId}/analysis`, base);
    url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
    return url.href;
}

export function connectAnalysis(url, renderer, onStatus) {
    let socket;
    let hello;
    let retry;
    let closed = false;

    const open = () => {
        onStatus('connecting');
        socket = new WebSocket(url);
        socket.binaryType = 'arraybuffer';
        socket.onmessage = ({ data }) => {
            if (typeof data === 'string') {
                hello = JSON.parse(data);
                renderer.setLayout(hello);
                onStatus('live', hello);
            } else {
                renderer.push(parseFrame(data, hello));
            }
        };
        socket.onclose = () => {
            renderer.reset();
            if (!closed) {
                onStatus('offline');
                retry = setTimeout(open, RETRY_MS);
            }
        };
    };
    open();

    return () => {
        closed = true;
        clearTimeout(retry);
        socket.close();
    };
}
