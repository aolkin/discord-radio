import assert from 'node:assert/strict';
import { test } from 'node:test';
import { freeSpot, nodeWidth, placeNodes } from '../src/dialogue-graph-layout.js';
import { drawLinks } from '../src/dialogue-graph-lines.js';

const node = (next, position) => ({ height: 120, next, position });

function assertApart(spots) {
    for (const [index, a] of spots.entries()) {
        for (const b of spots.slice(index + 1)) {
            const apart = Math.abs(a.x - b.x) >= nodeWidth || a.y + a.height <= b.y || b.y + b.height <= a.y;
            assert.ok(apart, `${JSON.stringify(a)} covers ${JSON.stringify(b)}`);
        }
    }
}

test('every step gets a place of its own, in columns by distance from the first', () => {
    // 0 leads to itself, 4 loops back, and nothing leads to 5 and 6.
    const spots = placeNodes([node([0, 1, 2]), node([3]), node([3, 4]), node([]), node([0, 1]), node([6]), node([5])]);
    assert.equal(spots.length, 7);
    assertApart(spots);
    const columns = [...new Set(spots.map(({ x }) => x))].sort((a, b) => a - b);
    assert.deepEqual(
        spots.map(({ x }) => columns.indexOf(x)),
        [0, 1, 1, 2, 2, 0, 1],
    );
});

test('a step without a place goes to a free spot and moves no other', () => {
    const positions = [
        { x: 300, y: 40 },
        { x: 580, y: 60 },
    ];
    const spots = placeNodes([node([1, 2], positions[0]), node([], positions[1]), node([]), node([])]);
    assert.deepEqual(
        spots.slice(0, 2).map(({ x, y }) => ({ x, y })),
        positions,
    );
    assertApart(spots);
});

test('a step that grew pushes down the steps it would cover', () => {
    const spots = placeNodes([node([], { x: 24, y: 100 }), { ...node([], { x: 24, y: 24 }), height: 200 }]);
    assert.equal(spots[1].y, 24);
    assertApart(spots);
});

test('a step goes past the steps in its way, in the direction it moves', () => {
    const others = [
        { x: 300, y: 300, height: 120 },
        { x: 300, y: 450, height: 120 },
    ];
    const past = (spot, direction) => freeSpot(others, { ...spot, height: 100 }, 0, direction);
    assert.ok(past({ x: 300, y: 210 }, [0, 1]).y >= 570);
    assert.ok(past({ x: 300, y: 560 }, [0, -1]).y <= 200);
    assert.ok(past({ x: 120, y: 300 }, [1, 0]).x >= 300 + nodeWidth);
    assert.ok(past({ x: 480, y: 300 }, [-1, 0]).x <= 300 - nodeWidth);
});

test('only a step in the way bends a line', () => {
    const [from, level, lower] = [
        { x: 24, y: 24, height: 120 },
        { x: 700, y: 24, height: 120 },
        { x: 700, y: 600, height: 120 },
    ];
    const bends = (to, ...others) => {
        const nodes = [from, to, ...others.map(([x, y]) => ({ x, y, height: 120 }))];
        return drawLinks([{ from, to, y: 110 }], nodes)[0].line.split('C').length - 2;
    };
    assert.equal(bends(level, [300, 900]), 0);
    assert.equal(bends(lower, [250, 560]), 0);
    assert.ok(bends(level, [300, 60]) > 0);
    assert.equal(bends(level, [250, 60], [480, 900]), bends(level, [250, 60]));
});
