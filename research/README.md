# Interpreter nghiên cứu

`rook-js` là JavaScript subset tự viết trước khi user chọn V8 làm backend của Rook.
Giữ để bảo toàn source và regression tests; package hiện tên `rook-js-research`.
Không được dùng để xử lý website thay cho V8 hoặc báo benchmark engine đầy đủ.

```sh
sh scripts/cargo.sh test -p rook-js-research --locked
```

Subset có primitive values, let/const, lexical scopes/TDZ, if/while, arithmetic,
short circuit và console; thiếu functions/objects/arrays/GC/full ECMAScript.
Không có OS sandbox riêng. Số test của crate này không phải test của V8 backend.
