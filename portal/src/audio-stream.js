document.addEventListener('alpine:init', () => {
    Alpine.directive('audio-stream', (element, { expression }, { evaluateLater, effect, cleanup }) => {
        const read = evaluateLater(expression);
        let connected = false;
        let setPlaying;
        const disconnect = () => {
            element.pause();
            element.removeAttribute('src');
            element.load();
        };
        element.addEventListener('pause', () => setPlaying(false));
        element.addEventListener('play', () => setPlaying(true));
        effect(() =>
            read((stream) => {
                setPlaying = stream.setPlaying;
                element.volume = stream.volume;
                if (stream.playing === connected) {
                    return;
                }
                connected = stream.playing;
                if (stream.playing) {
                    element.src = stream.src;
                    element.load();
                    element.play();
                } else {
                    disconnect();
                }
            }),
        );
        cleanup(disconnect);
    });
});
