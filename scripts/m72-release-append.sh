#!/usr/bin/env bash
# m72-release-append.sh —— Release v0.54.0 M72 增补（m72fix ISO 对件 + NOTES/SHA256SUMS 撤销重传 + body PATCH）
set -u
GH_TOKEN=$(cat /tmp/gh_token)
API=https://api.github.com/repos/BeiXiangGuMao/LuminaOS
REL_ID=488060973
ISO="/home/z/my-project/download/lumina-os-v0.54.0-m72fix.iso"
SHA="/home/z/my-project/download/lumina-os-v0.54.0-m72fix.iso.sha256"
NOTES="/home/z/my-project/releases/RELEASE_NOTES-v0.54.0.md"
SUMS="/tmp/sha256sums-m72.txt"
OS_DIR="/home/z/my-project"

asset_id() { # $1 = name
  curl -s -m 30 -H "Authorization: Bearer $GH_TOKEN" "$API/releases/$REL_ID/assets" \
    | python3 -c 'import json,sys;d=json.load(sys.stdin);a=[x["id"] for x in d if x["name"]=="'"$1"'"];print(a[0] if a else "")'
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

# 0) 摘要预计算（三方逐位对账基线）
ISO_SHA=$(sha256sum "$ISO" | cut -d' ' -f1)
echo "[digest] m72fix iso = $ISO_SHA"

# 1) 新资产对件
upload "$ISO" "lumina-os-v0.54.0-m72fix.iso"
upload "$SHA" "lumina-os-v0.54.0-m72fix.iso.sha256"

# 2) NOTES 撤销重传（M72 增补节随批——digest 随行刷新）
del_asset "RELEASE_NOTES-v0.54.0.md"
upload "$NOTES" "RELEASE_NOTES-v0.54.0.md"
NOTES_SHA=$(sha256sum "$NOTES" | cut -d' ' -f1)
echo "[digest] notes = $NOTES_SHA"

# 3) SHA256SUMS 撤销重传（四行口径维持——NOTES 行 digest 刷新）
cat > "$SUMS" << EOF
6f993fdeb0e6d71c5aef6cc9faf527266c0d6eb71916380321c088caf1ce0b72  artifacts.tar.gz
529c8a7da13b40e4422ae4278d1aea8bd4779fcaf04de8f2dafcd3447d11f8fe  src.tar.gz
${NOTES_SHA}  RELEASE_NOTES-v0.54.0.md
7f509e5e732d69cfe40ac6f2b3ddcebf4983e9c5ec390ca10eb5df5c4f10e0d5  lumina-os-v0.54.0.iso
EOF
del_asset "SHA256SUMS"
upload "$SUMS" "SHA256SUMS"

# 4) release body PATCH（页面 = 资产 = in-tree 三方一致）
BODY=$(python3 -c "import json,sys;print(json.dumps(open(sys.argv[1]).read()))" "$NOTES")
curl -s -m 60 -X PATCH -H "Authorization: Bearer $GH_TOKEN" -H "Content-Type: application/json" \
  -d "{\"body\":$BODY}" "$API/releases/$REL_ID" | python3 -c 'import json,sys;d=json.load(sys.stdin);print("body patched:", d.get("updated_at",""))'

# 5) 资产实态对账
curl -s -m 30 -H "Authorization: Bearer $GH_TOKEN" "$API/releases/$REL_ID/assets" \
  | python3 -c 'import json,sys;d=json.load(sys.stdin);[print(f"  {x[\"name\"]}: {x[\"size\"]}B {x.get(\"digest\",\"\")[:19]}") for x in d]'
echo "== done =="
