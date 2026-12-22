// scripts/latest-json.mjs: chữ ký minisign và dạng của latest.json (release.yml dùng, app đã cài đọc)
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { checkSignature, latestJson } from '../../scripts/latest-json.mjs';

const b64 = (s) => Buffer.from(s).toString('base64');

function signer() {
  const { publicKey, privateKey } = generateKeyPairSync('ed25519');
  const id = randomBytes(8);
  const raw = publicKey.export({ format: 'der', type: 'spki' }).subarray(-32);
  return {
    pub: b64(`untrusted comment: minisign public key\n${Buffer.concat([Buffer.from('Ed'), id, raw]).toString('base64')}\n`),
    sign(data, trusted) {
      const sig = sign(null, createHash('blake2b512').update(data).digest(), privateKey);
      const all = sign(null, Buffer.concat([sig, Buffer.from(trusted)]), privateKey);
      const line = Buffer.concat([Buffer.from('ED'), id, sig]).toString('base64');
      return b64(`untrusted comment: signature\n${line}\ntrusted comment: ${trusted}\n${all.toString('base64')}\n`);
    },
  };
}

test('chữ ký cập nhật: đúng khoá và đúng tệp thì qua, còn lại đều dừng', () => {
  const a = signer();
  const data = randomBytes(5000);
  const sig = a.sign(data, 'timestamp:1\tfile:Vietnamese’s setup.exe\tversion:9.9.9');
  assert.match(checkSignature(data, sig, a.pub), /version:9\.9\.9$/);

  const changed = Buffer.from(data);
  changed[100] ^= 1;
  assert.throws(() => checkSignature(changed, sig, a.pub), /không khớp/);
  assert.throws(() => checkSignature(data, sig, signer().pub), /khoá khác/);
  const comment = b64(Buffer.from(sig, 'base64').toString().replace('9.9.9', '9.9.8'));
  assert.throws(() => checkSignature(data, comment, a.pub), /đã bị sửa/);
  assert.throws(() => checkSignature(data, '', a.pub), /\.sig/);
  assert.throws(() => checkSignature(data, sig, ''), /Khoá công khai/);
});

test('latest.json: đủ trường plugin updater cần, địa chỉ tải theo version', () => {
  const j = latestJson({ version: '1.2.3', name: 'a_1.2.3_x64-setup.exe', signature: 'c2ln\n', notes: 'n', repo: 'o/r', date: new Date(0) });
  assert.deepEqual(Object.keys(j), ['version', 'notes', 'pub_date', 'platforms']);
  assert.equal(j.pub_date, '1970-01-01T00:00:00.000Z');
  for (const p of ['windows-x86_64', 'windows-x86_64-nsis']) {
    assert.deepEqual(j.platforms[p], { signature: 'c2ln', url: 'https://github.com/o/r/releases/download/v1.2.3/a_1.2.3_x64-setup.exe' });
  }
});
