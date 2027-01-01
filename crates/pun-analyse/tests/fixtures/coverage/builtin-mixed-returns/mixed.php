<?php

namespace BuiltinMixedReturns;

class Own
{
	public function give(): mixed
	{
		return 1;
	}
}

class Result implements \ArrayAccess
{
	public function offsetExists($offset): bool
	{
		return true;
	}

	public function offsetGet($offset): mixed
	{
		return 1;
	}

	public function offsetSet($offset, $value): void
	{
	}

	public function offsetUnset($offset): void
	{
	}
}

/** @param object|callable $macro */
function macro(string $name, $macro): void
{
}

function takes(string $s): void
{
}

function f(\ReflectionMethod $method, \ReflectionFunction $function, \Closure $closure, Own $own, object $object): void
{
	takes($method->invoke($object));
	takes($method->invokeArgs($object, []));
	takes($function->invoke());
	takes($closure->__invoke());
	takes($own->give());
	takes(unserialize('x'));
	macro('a', $method->invoke($object));
	macro('b', unserialize('x'));
}

function offsets(Result $result, mixed $mixed, array $array): void
{
	takes($result['x']);
	takes($result['x']['y']);
	echo $result['x']['y'];
	takes($mixed['x']['y']);
	$copy = $result['x'];
	takes($copy);
	takes($array['x']);
}
