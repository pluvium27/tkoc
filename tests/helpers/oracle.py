#!/usr/bin/env python3
"""Python tokenizers oracle for tkoc QA (tokenizers 0.23.3).

Reads a JSON request and writes one JSON result:
  request: {tokenizerDir, tokenizers:[{name,path}], files:[{id,path}]}
  result:  {python, tokenizersVersion, tokenizers:{...}, files:{id:{...}}}
Valid UTF-8 files get `tokens`; invalid files get `lossyTokens` from
errors='replace' (the tkoc ABI itself uses Rust's lossy decoding).
"""
import argparse
import gzip
import hashlib
import json
import os
import sys


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--request', required=True)
    parser.add_argument('--output', required=True)
    args = parser.parse_args()

    try:
        import tokenizers
        from tokenizers import Tokenizer
    except Exception as exc:  # pragma: no cover
        print('oracle: python tokenizers is unavailable: %s' % exc, file=sys.stderr)
        return 2

    with open(args.request, encoding='utf-8') as handle:
        request = json.load(handle)

    result = {
        'python': sys.version.split()[0],
        'tokenizersVersion': tokenizers.__version__,
        'tokenizers': {},
        'files': {},
    }
    loaded = {}
    for spec in request['tokenizers']:
        name = spec['name']
        full = os.path.join(request['tokenizerDir'], spec['path'])
        with open(full, 'rb') as handle:
            raw = handle.read()
        if raw[:2] == b'\x1f\x8b':
            raw = gzip.decompress(raw)
        document = json.loads(raw)
        model = document.get('model') or {}
        vocab = model.get('vocab') or {}
        merges = model.get('merges') or []
        added = document.get('added_tokens') or []
        tokenizer = Tokenizer.from_str(raw.decode('utf-8'))
        loaded[name] = tokenizer
        result['tokenizers'][name] = {
            'sha256': hashlib.sha256(raw).hexdigest(),
            'vocabSize': len(vocab),
            'mergeCount': len(merges),
            'addedTokens': len(added),
            'pythonVocabSize': tokenizer.get_vocab_size(with_added_tokens=False),
            'pythonAddedTokens': len(tokenizer.get_added_tokens_decoder()),
        }

    for item in request['files']:
        file_id = item['id']
        record = {}
        try:
            with open(item['path'], 'rb') as handle:
                data = handle.read()
            record['bytes'] = len(data)
            try:
                text = data.decode('utf-8')
            except UnicodeDecodeError as exc:
                record['validUtf8'] = False
                record['decodeError'] = str(exc)
                lossy = data.decode('utf-8', errors='replace')
                record['lossyTokens'] = {
                    name: len(tok.encode(lossy, add_special_tokens=False).ids)
                    for name, tok in loaded.items()
                }
                record['lossyReplacementCount'] = lossy.count('\ufffd')
            else:
                record['validUtf8'] = True
                record['tokens'] = {
                    name: len(tok.encode(text, add_special_tokens=False).ids)
                    for name, tok in loaded.items()
                }
        except Exception as exc:
            record['error'] = '%s: %s' % (type(exc).__name__, exc)
        result['files'][file_id] = record

    with open(args.output, 'w', encoding='utf-8') as handle:
        json.dump(result, handle, ensure_ascii=False, indent=1)
    print('oracle: %d tokenizers, %d files -> %s' % (len(loaded), len(request['files']), args.output))
    return 0


if __name__ == '__main__':
    sys.exit(main())
