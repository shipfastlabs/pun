<?php

namespace InstancePropertyReadsOpen;

class Open {}

abstract class Abstracted {}

interface Contract {}

/** @property-read int $magicValue */
class OpenMagicTagged
{
    public function __get(string $name): mixed
    {
        return 1;
    }
}

#[\AllowDynamicProperties]
class OpenDynamic {}

final class FinalEmpty {}

#[\AllowDynamicProperties]
final class FinalDynamic {}

class WithValue
{
    public int $value = 0;
}

final class Reader
{
    public ?string $out = null;

    /** A read of a property that a class that is not final lacks is ErrorType, as on a final class; a `__get` with a
     * tag reads the tag. */
    public function reads(Open $open, Abstracted $abstracted, Contract $contract, OpenMagicTagged $tagged, OpenDynamic $dynamic, FinalDynamic $finalDynamic, \stdClass $std): void
    {
        \PHPStan\dumpType($open->missing);
        \PHPStan\dumpType($abstracted->missing);
        \PHPStan\dumpType($contract->missing);
        \PHPStan\dumpType($tagged->magicValue);
        \PHPStan\dumpType($dynamic->missing);
        \PHPStan\dumpType($finalDynamic->missing);
        \PHPStan\dumpType($std->missing);
    }

    public function nullableReceivers(?Open $maybe): void
    {
        \PHPStan\dumpType($maybe?->missing);
        \PHPStan\dumpType($maybe->missing);
    }

    public function unions(Open|WithValue $either, FinalEmpty $final): void
    {
        \PHPStan\dumpType($either->value);
        \PHPStan\dumpType($final->missing ?? 'fallback');
        \PHPStan\dumpType(isset($either->missing));
    }

    /** A guard on a failed read is not always true, so the code after it stays reachable. */
    public function openGuard(Open $open): void
    {
        $value = $open->missing;

        if ($value === null) {
            return;
        }

        $this->out = 'reached';
    }

    /** The isset-success edge of `??` keeps the fetch, so the guard after it is not always false. */
    public function coalescedGuard(Open $open): void
    {
        $label = $open->missing ?? 'none';
        \PHPStan\dumpType($open->missing);

        if ($open->missing !== null) {
            $this->out = $label;
        }
    }

    /** A nullable receiver too: the read after the `??` is not `null`, so the guard on it stays. */
    public function nullableCoalescedGuard(?Open $open): string
    {
        $label = $open->missing ?? 'none';
        $value = $open->missing;
        \PHPStan\dumpType($value);

        if ($value === null) {
            return 'empty';
        }

        return $label;
    }

    public function dynamicGuard(OpenDynamic $dynamic): void
    {
        $value = $dynamic->missing;

        if ($value === null) {
            return;
        }

        $this->out = 'reached';
    }
}

class Base
{
    public ?string $out = null;

    public function selfGuard(): void
    {
        $value = $this->missing;

        if ($value === null) {
            return;
        }

        $this->out = 'reached';
    }
}
