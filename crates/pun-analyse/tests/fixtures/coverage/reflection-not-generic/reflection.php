<?php

namespace ReflectionNotGeneric;

use function PHPStan\dumpType;

class Holder
{
	public int $count = 0;

	public function reflect(): void
	{
		$property = new \ReflectionProperty($this, 'count');
		dumpType($property);
		dumpType((new \ReflectionClass($this))->getProperty('count'));
		dumpType((new \ReflectionClass($this))->getMethod('reflect'));
		dumpType(new \ReflectionMethod($this, 'reflect'));
		dumpType(new \ReflectionClassConstant($this, 'X'));
		dumpType(new \ReflectionClass($this));
		if (method_exists($property, 'isVirtual')) {
			echo $property->isVirtual();
		}
		dumpType($property->getValue($this));
	}
}

function reflected(\ReflectionProperty $property, \ReflectionMethod $method): void
{
	dumpType($property);
	dumpType($method->getClosure(new Holder()));
	dumpType($method->invoke(new Holder()));
}
