document.addEventListener('alpine:init', () => {
    Alpine.directive('audio-stream', (element, { expression }, { evaluateLater, effect, cleanup }) => {
        const read = evaluateLater(expression);
        let connected = false;
        const disconnect = () => {
            element.pause();
            element.removeAttribute('src');
            element.load();
        };
        effect(() =>
            read(({ src, playing, volume }) => {
                element.volume = volume;
                if (playing === connected) {
                    return;
                }
                connected = playing;
                if (playing) {
                    element.src = src;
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
