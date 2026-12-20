#!/usr/bin/env bash
# m71-release-append.sh —— Release v0.54.0 M71 增补（m71fix ISO 对件 + NOTES/SHA256SUMS 撤销重传 + body PATCH）
set -u
GH_TOKEN=$(cat /tmp/gh_token)
API=https://api.github.com/repos/BeiXiangGuMao/LuminaOS
REL_TAG="v0.54.0"
ISO="/home/z/lumina-build/artifacts/image/lumina-os-v0.54.0-m71fix.iso"
SHA="/home/z/lumina-build/artifacts/image/lumina-os-v0.54.0-m71fix.iso.sha256"
NOTES="/home/z/my-project/releases/RELEASE_NOTES-v0.54.0.md"
SUMS="/tmp/sha256sums-new.txt"
OS_DIR="/home/z/my-project"

REL_ID=$(curl -s -m 30 -H "Authorization: Bearer $GH_TOKEN" "$API/releases/tags/$REL_TAG" | python3 -c 'import json,sys;print(json.load(sys.stdin)["id"])')
echo "release id=$REL_ID"

asset_id() { # $1 = name
  curl -s -m 30 -H "Authorization: Bearer $GH_TOKEN" "$API/releases/$REL_ID/assets" \
    | python3 -c "import json,sys;d=json.load(sys.stdin);a=[x['id'] for x in d if x['name']=='$1'];print(a[0] if a else '')"
}

del_asset() { # $1 = name
  local id=$(asset_id "$1")
  if [ -n "$id" ]; then
    curl -s -m 30 -X DELETE -H "Authorization: Bearer $GH_TOKEN" "$API/releases/assets/$id"
    echo "[deleted] $1 (id=$id)"
  fi
}

upload() { # $1 = path, $2 = name
  local ok=0
  for i in 1 2 3 4 5; do
    r=$(curl -s -m 600 -X POST -H "Authorization: Bearer $GH_TOKEN" -H "Content-Type: application/octet-stream" \
      --data-binary "@$1" "https://uploads.github.com/repos/BeiXiangGuMao/LuminaOS/releases/$REL_ID/assets?name=$2" \
      | python3 -c 'import json,sys;d=json.load(sys.stdin);print(d.get("state",d.get("message","")))' 2>/dev/null)
    if [ "$r" = "uploaded" ]; then echo "[ok] $2"; ok=1; break; fi
    echo "  retry $i ($r)"; sleep 4
  done
  [ "$ok" = "1" ] || { echo "[fail] $2"; exit 1; }
}

# 1) 新资产对件
upload "$ISO" "lumina-os-v0.54.0-m71fix.iso"
upload "$SHA" "lumina-os-v0.54.0-m71fix.iso.sha256"

# 2) NOTES / SHA256SUMS 撤销重传（digest 随批刷新）
del_asset "RELEASE_NOTES-v0.54.0.md"
del_asset "SHA256SUMS"
upload "$NOTES" "RELEASE_NOTES-v0.54.0.md"
upload "$SUMS" "SHA256SUMS"

# 3) release body PATCH（页面 = 资产 = in-tree 三方一致）
BODY=$(python3 -c "import json,sys;print(json.dumps(open(sys.argv[1]).read()))" "$NOTES")
curl -s -m 60 -X PATCH -H "Authorization: Bearer $GH_TOKEN" -H "Content-Type: application/json" \
  -d "{\"body\":$BODY}" "$API/releases/$REL_ID" | python3 -c 'import json,sys;d=json.load(sys.stdin);print("body patched:", d.get("updated_at",""))'

echo "== done =="
