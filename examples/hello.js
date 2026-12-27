const name = "Rook";
let count = 0;
let total = 0;
while (count < 10) {
    total = total + count;
    count = count + 1;
}
if (total === 45) {
    console.log(name + ": JavaScript engine tự viết bằng Rust", total);
} else {
    console.log("unexpected result");
}
