// ares_status_monitor.lsl
//
// For BorAIlis's Nanite Systems sidecar (ns_sidecar.py). Grown from RoboBot's
// ares_battery_monitor.lsl: the same battery lines, plus health, a level now and
// then, and a dump of the kernel's whole status record.
//
// Pure LSL: paste into a new script inside the ARES unit's own linkset (it needs
// modify permission there). It reads the kernel's `status` linkset data on a timer
// and llOwnerSay()s fixed-format lines, which only the avatar hears and which the
// sidecar believes (an owner-say can only come from the avatar's own objects):
//
//   battery: low (18%)     battery: critical (4%)    battery: ok (25%)
//   battery: charging (25%)   battery: unplugged (25%)   battery: level (55%)
//   health: damaged (60%)  health: critical (15%)    health: repaired (100%)
//   health: ok (90%)       health: level (80%)
//   ares status: {...the whole status record...}
//
// Health: ARES keeps it in its `repair` linkset-data record, as `integrity` (0 to 1),
// beside `autorepair` and `autorepairing`. HEALTH_RECORD and HEALTH_KEY name them;
// set HEALTH_KEY to "" to report the battery only. A value from 0 to 1 is read as a
// ratio, a larger one as a percentage. Touching the unit (the owner) or resetting the
// script owner-says the whole `status` record ("ares status: ..."), which the sidecar
// keeps in body-status.json.

string HEALTH_RECORD = "repair";
string HEALTH_KEY = "integrity";

float BATTERY_LOW = 0.20;
float BATTERY_CRITICAL = 0.05;
float HEALTH_DAMAGED = 0.70;
float HEALTH_CRITICAL = 0.25;
float TIMER_INTERVAL = 30.0;   // seconds between checks
integer LEVEL_EVERY = 20;      // a "level" line every this many checks (10 minutes)

integer gPrimed = FALSE;
integer gCharging = FALSE;
integer gBattery = 0;          // 0 ok, 1 low, 2 critical
integer gHealth = 0;           // 0 ok, 1 damaged, 2 critical
integer gTicks = 0;
integer gLevelDue = FALSE;  // the timer asks check() for a "level" line

string pct(float ratio)
{
    return (string)llRound(ratio * 100.0) + "%";
}

float asRatio(string value)
{
    float v = (float)value;
    if (v > 1.0) v = v / 100.0;
    if (v < 0.0) v = 0.0;
    if (v > 1.0) v = 1.0;
    return v;
}

integer band(float ratio, float warn, float critical)
{
    if (ratio <= critical) return 2;
    if (ratio <= warn) return 1;
    return 0;
}

dumpStatus()
{
    string status = llLinksetDataRead("status");
    if (status == "") llOwnerSay("ares status: {}");
    else llOwnerSay("ares status: " + status);
}

check()
{
    string status = llLinksetDataRead("status");
    if (status == "") return;   // the kernel may still be starting

    string rawCharge = llJsonGetValue(status, ["charge-ratio"]);
    if (rawCharge == JSON_INVALID || rawCharge == JSON_NULL || rawCharge == "") return;   // no reading: say nothing
    float charge = asRatio(rawCharge);
    integer charging = (integer)llJsonGetValue(status, ["charging"]);
    integer battery = band(charge, BATTERY_LOW, BATTERY_CRITICAL);

    integer hasHealth = FALSE;
    float health = 1.0;
    integer healthBand = 0;
    if (HEALTH_KEY != "")
    {
        string raw = llJsonGetValue(llLinksetDataRead(HEALTH_RECORD), [HEALTH_KEY]);
        if (raw != JSON_INVALID && raw != JSON_NULL && raw != "")
        {
            hasHealth = TRUE;
            health = asRatio(raw);
            healthBand = band(health, HEALTH_DAMAGED, HEALTH_CRITICAL);
        }
    }

    if (!gPrimed)
    {
        // the first reading: say where things stand, once
        gPrimed = TRUE;
        gCharging = charging;
        gBattery = battery;
        gHealth = healthBand;
        llOwnerSay("battery: level (" + pct(charge) + ")");
        if (hasHealth) llOwnerSay("health: level (" + pct(health) + ")");
        return;
    }

    if (charging != gCharging)
    {
        if (charging) llOwnerSay("battery: charging (" + pct(charge) + ")");
        else llOwnerSay("battery: unplugged (" + pct(charge) + ")");
        gCharging = charging;
    }
    if (battery != gBattery)
    {
        if (battery == 2 && !charging) llOwnerSay("battery: critical (" + pct(charge) + ")");
        else if (battery == 1 && gBattery == 0 && !charging) llOwnerSay("battery: low (" + pct(charge) + ")");
        else if (battery == 0) llOwnerSay("battery: ok (" + pct(charge) + ")");
        gBattery = battery;
    }
    if (hasHealth && healthBand != gHealth)
    {
        if (healthBand == 2) llOwnerSay("health: critical (" + pct(health) + ")");
        else if (healthBand == 1 && gHealth == 0) llOwnerSay("health: damaged (" + pct(health) + ")");
        else if (healthBand == 0) llOwnerSay("health: repaired (" + pct(health) + ")");
        gHealth = healthBand;
    }

    if (gLevelDue)
    {
        gLevelDue = FALSE;
        llOwnerSay("battery: level (" + pct(charge) + ")");
        if (hasHealth) llOwnerSay("health: level (" + pct(health) + ")");
    }
}

default
{
    state_entry()
    {
        dumpStatus();
        llSetTimerEvent(TIMER_INTERVAL);
        check();
    }

    on_rez(integer start)
    {
        gPrimed = FALSE;
        check();
    }

    touch_start(integer n)
    {
        if (llDetectedKey(0) == llGetOwner()) dumpStatus();
    }

    linkset_data(integer action, string name, string value)
    {
        if (name == "status" || name == HEALTH_RECORD) check();
    }

    timer()
    {
        gTicks = gTicks + 1;
        if (gTicks >= LEVEL_EVERY)
        {
            gTicks = 0;
            gLevelDue = TRUE;
        }
        check();
    }
}
