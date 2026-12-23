export trait Foo {
  message = 'Hello World!!!!';

  function bar() {
    console.log(this.message);
  }
}