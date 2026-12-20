class Task {
    constructor(name) { this.name = name; }
    run(values) { return values.map(x => x * 2).reduce((a, b) => a + b, 0); }
}
const task = new Task('Rook');
console.log(task.name, task.run([1, 2, 3]));
Promise.resolve('V8 worker ready').then(message => console.log(message));
