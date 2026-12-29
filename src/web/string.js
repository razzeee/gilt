function isScalarString(value) {
  return typeof value === 'string' && !/[\uD800-\uDFFF]/u.test(value);
}
