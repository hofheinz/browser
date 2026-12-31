#!/usr/bin/env python3
"""Decrypts the test vector of the vault format with libsodium instead of our Rust code.

Follows docs/FORMAT.md, section 5, literally. Needs PyNaCl:  pip install pynacl
"""

import base64
import hashlib
import hmac
import json
import pathlib
import struct
import unicodedata
import zlib

from nacl.bindings import crypto_aead_xchacha20poly1305_ietf_decrypt as decrypt
from nacl.pwhash import argon2id

VECTOR = pathlib.Path(__file__).parents[2] / "core/testdata/vault.json"


def unb64(text):
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def hkdf(key, salt, info):
    extracted = hmac.new(salt, key, hashlib.sha256).digest()
    return hmac.new(extracted, info.encode() + b"\x01", hashlib.sha256).digest()


def open_vault(vault, password):
    kdf = vault["kdf"]
    assert kdf["name"] == "argon2id" and kdf["p"] == 1  # libsodium supports one lane only
    vault_id = unb64(vault["id"])
    password_key = argon2id.kdf(
        32,
        unicodedata.normalize("NFC", password).encode(),
        unb64(kdf["salt"]),
        opslimit=kdf["t"],
        memlimit=kdf["m"] * 1024,
    )
    authenticated = "{} {} {} {} {} {} {} {} {}".format(
        vault["format"], vault["major"], vault["id"], vault["epoch"],
        kdf["name"], kdf["m"], kdf["t"], kdf["p"], kdf["salt"],
    )
    wrapped = unb64(vault["key"])
    key = hkdf(password_key, vault_id, "browser-sync 1 wrap")
    return decrypt(wrapped[24:], authenticated.encode(), wrapped[:24], key)


def open_file(vault, master, device, data):
    vault_id = unb64(vault["id"])
    epoch = vault["epoch"]
    header = data[:100]
    magic, file_vault, file_epoch, file_device, counter, nonce, commitment = struct.unpack(
        "<8s16sI8sQ24s32s", header
    )
    assert magic == b"brwsync\x01"
    assert (file_vault, file_epoch, file_device) == (vault_id, epoch, bytes.fromhex(device))
    assert commitment == hkdf(master, vault_id, f"browser-sync 1 commit {epoch} {device}")
    key = hkdf(master, vault_id, f"browser-sync 1 file {epoch} {device}")
    plain = decrypt(data[100:], header, nonce, key)
    (length,) = struct.unpack("<I", plain[:4])
    assert not any(plain[4 + length:]), "padding must be zero"
    return counter, zlib.decompress(plain[4 : 4 + length], wbits=-15).decode()


def main():
    v = json.loads(VECTOR.read_text())
    master = open_vault(v["vault"], v["password"])
    key = "browser-vault-key:1:{}:{}:{}".format(
        v["vault"]["id"], v["vault"]["epoch"], base64.urlsafe_b64encode(master).decode().rstrip("=")
    )
    assert key == v["key"]
    assert open_file(v["vault"], master, v["device"], unb64(v["file"])) == (v["counter"], v["snapshot"])
    print("vault test vector: ok")


if __name__ == "__main__":
    main()
