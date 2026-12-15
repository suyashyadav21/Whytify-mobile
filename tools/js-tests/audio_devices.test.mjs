import test from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const { normalizeOutputs, resolveDeviceLoss } = require('../../assets/audio_devices.js');

test('normalizeOutputs filters non-outputs, deduplicates, and labels empty labels as Output N', () => {
  const out = normalizeOutputs([
    { kind: 'audioinput', deviceId: 'mic-1', label: 'Mic' },
    { kind: 'audiooutput', deviceId: 'default', label: '' },
    { kind: 'audiooutput', deviceId: 'spkr-1', label: '  Speakers (Realtek)  ' },
    { kind: 'audiooutput', deviceId: 'spkr-1', label: 'Duplicate' },
    { kind: 'audiooutput', deviceId: 'hdmi-2', label: '   ' },
    { kind: 'audiooutput', deviceId: '', label: 'Ignored' },
  ]);
  assert.deepEqual(out, [
    { id: 'default', label: 'Output 1' },
    { id: 'spkr-1', label: 'Speakers (Realtek)' },
    { id: 'hdmi-2', label: 'Output 3' },
  ]);
});

test('resolveDeviceLoss falls back to default when selected device disappears', () => {
  const list = [{ id: 'default', label: 'Default' }, { id: 'spkr-1', label: 'Speakers' }];
  assert.deepEqual(resolveDeviceLoss(list, ''), { lost: false, nextId: '' });
  assert.deepEqual(resolveDeviceLoss(list, 'spkr-1'), { lost: false, nextId: 'spkr-1' });
  assert.deepEqual(resolveDeviceLoss(list, 'usb-dac'), { lost: true, nextId: '' });
});
