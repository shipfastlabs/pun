<?php

namespace Rector\Tests\CodeQuality\Rector\If_\ExplicitNullableObjectInstanceRector\Oracle;

use Attribute;
use ReflectionAttribute;
use ReflectionClass;
use ReflectionMethod;

enum Ability: string
{
    case Edit = 'edit';
}

final class Plain
{
    public string $value = 'plain';
}

#[Attribute(Attribute::TARGET_METHOD)]
final readonly class Requires
{
    public function __construct(public Ability $ability, public ?Plain $plain = null) {}
}

final class ReflectionAttributes
{
    public function attributeEnum(object $policy, string $method, string $ability): ?string
    {
        $requires = (new ReflectionMethod($policy, $method))->getAttributes(Requires::class)[0] ?? null;
        $required = $requires?->newInstance()->ability;

        if ($required === null || $required->value === $ability) {
            return null;
        }

        return $required->value;
    }

    public function attributeInstance(?ReflectionAttribute $attribute): bool
    {
        return $attribute?->newInstance()->plain !== null;
    }

    public function classInstance(ReflectionClass $class): bool
    {
        $plain = $class->newInstanceWithoutConstructor()->plain;

        return $plain === null;
    }

    public function declaredEnum(?Requires $requires): ?string
    {
        $required = $requires?->ability;

        if ($required === null) {
            return null;
        }

        return $required->value;
    }

    public function declaredClass(?Requires $requires): bool
    {
        return $requires?->plain !== null;
    }
}
-----
<?php

namespace Rector\Tests\CodeQuality\Rector\If_\ExplicitNullableObjectInstanceRector\Oracle;

use Attribute;
use ReflectionAttribute;
use ReflectionClass;
use ReflectionMethod;

enum Ability: string
{
    case Edit = 'edit';
}

final class Plain
{
    public string $value = 'plain';
}

#[Attribute(Attribute::TARGET_METHOD)]
final readonly class Requires
{
    public function __construct(public Ability $ability, public ?Plain $plain = null) {}
}

final class ReflectionAttributes
{
    public function attributeEnum(object $policy, string $method, string $ability): ?string
    {
        $requires = (new ReflectionMethod($policy, $method))->getAttributes(Requires::class)[0] ?? null;
        $required = $requires?->newInstance()->ability;

        if ($required === null || $required->value === $ability) {
            return null;
        }

        return $required->value;
    }

    public function attributeInstance(?ReflectionAttribute $attribute): bool
    {
        return $attribute?->newInstance()->plain !== null;
    }

    public function classInstance(ReflectionClass $class): bool
    {
        $plain = $class->newInstanceWithoutConstructor()->plain;

        return $plain === null;
    }

    public function declaredEnum(?Requires $requires): ?string
    {
        $required = $requires?->ability;

        if (!$required instanceof \Rector\Tests\CodeQuality\Rector\If_\ExplicitNullableObjectInstanceRector\Oracle\Ability) {
            return null;
        }

        return $required->value;
    }

    public function declaredClass(?Requires $requires): bool
    {
        return $requires?->plain instanceof \Rector\Tests\CodeQuality\Rector\If_\ExplicitNullableObjectInstanceRector\Oracle\Plain;
    }
}
