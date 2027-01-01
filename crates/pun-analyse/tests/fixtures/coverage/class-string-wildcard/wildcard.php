<?php

namespace ClassStringWildcard;

class Box
{
	/** @param class-string<*> $class */
	public function __construct(public string $class)
	{
	}
}

/**
 * @param class-string<*> $class
 * @return class-string<*>|null
 */
function resolve(string $class): ?string
{
	return $class;
}

/** @param array<class-string<*>> $classes */
function many(array $classes): void
{
	foreach ($classes as $class) {
		resolve($class);
	}
}

function callers(string $name, Box $box): void
{
	resolve($name);
	resolve(\stdClass::class);
	resolve(resolve($box->class) ?? \stdClass::class);
	new Box($name);
	new Box(Box::class);
	many([$name, \stdClass::class]);
}

/**
 * @param class-string<*> $any
 * @param class-string $class
 * @param class-string<Box> $box
 */
function truthiness(string $any, string $class, string $box, object $object): void
{
	if ($any) {
		echo 1;
	}
	if (!$class) {
		echo 2;
	}
	echo $box ? 3 : 4;
	echo $any === '' ? 5 : 6;
	echo $class === '' ? 7 : 8;
	if ($object::class && get_class($object)) {
		echo 9;
	}
	if (Box::class) {
		echo 10;
	}
}

/** @param class-string<*> $any */
function existing(string $any): object
{
	if (class_exists($any)) {
		new \ReflectionClass($any);

		return new $any();
	}
	new \ReflectionClass($any);

	return new \stdClass();
}

/** @param class-string $class */
function methods(string $class, mixed $handler): int
{
	if (method_exists($class, 'handle')) {
		if ($class) {
			echo 1;
		}
	}
	if ($handler) {
		$method = method_exists($handler, 'handle') ? 'handle' : '__invoke';
		$handler->{$method}();
	}
	if ($class) {
		return 1;
	}

	return 2;
}

/**
 * @param class-string<*> $any
 * @param class-string $class
 */
function same(string $any, string $class): void
{
	if ($any === $class) {
		echo 1;
	}
	if ($class === $any) {
		echo 2;
	}
}

/**
 * @template T of object
 * @param class-string<T> $class
 */
function templated(string $class): void
{
	if (method_exists($class, 'handle')) {
		if ($class) {
			echo 1;
		}
	}
}
