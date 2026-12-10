import argparse
from pathlib import Path
import yaml
import tomli_w
import re

'''
Scan the provided folder recursively until we find all tkape files
'''
def recurseFolder(folder, output, enable, quiet, accessor, root=None): 
    if root is None:
        root = folder
    
    for entry in folder.iterdir():
        # Ignore the !Disabled folder by default
        if entry.name == "!Disabled" and not enable:
            continue
        # Module Kape files are not supported yet
        if entry.is_file() and entry.suffix == ".tkape":
            parseTKape(entry, quiet, accessor, output, root, enable)
            continue
        if not entry.is_dir():
            continue
        
        recurseFolder(entry, output, enable, quiet, accessor, root)

'''
Scan the provided folder recursively until we find a specific tkape file
Used to bundle Compound Kape collections
'''
def findKapeFile(folder, filename, enable=False):
    try:
        entries = list(folder.iterdir())
    except PermissionError:
        return None

    for entry in entries:
        if entry.name == "!Disabled" and not enable:
            continue

        # The Kape file names are case sensitive lol
        if str(entry.name).lower() == filename.lower():
            return entry
        if not entry.is_dir():
            continue
        result = findKapeFile(entry, filename, enable)
        if result != None:
            return result

'''
Parse the Kape file and convert to TOML file
A Kape file is just a YAML file
'''
def parseTKape(kape, quiet, accessor, output=None, root=None, enable=False):
    with open(kape, 'r') as file:
        data = yaml.load(file, Loader=yaml.SafeLoader)
    meta = {}
    meta['output'] = {
        'name': kape.name,
        'directory': './tmp',
        'format': 'json',
        'compress': False,
        'endpoint_id': data.get('Id'),
        'collection_id': 1,
        'destination': 'local',
    }

    recreate = data.get('RecreateDirectories')

    targets = data.get('Targets')
    meta['artifacts'] = []
    options = {
        'artifact_name': 'triage',
        'triage': {},
    }
    triage_targets = {
        'source': accessor,
        'targets': [],
    }
    triage_targets['targets'] = parseTargets(targets, kape, recreate, quiet, accessor, root, enable)
    options['triage'] = triage_targets
    meta['artifacts'].append(options)
    if output == None:
        return options

    relative_dir = kape.parent.relative_to(root) if root is not None else Path(kape.parent.name)

    out_path = Path(output) / relative_dir
    out_path.mkdir(parents=True, exist_ok=True)
    with open(out_path/f"{kape.stem}.toml", 'wb') as file:
        tomli_w.dump(meta, file)

'''
Parse the Targets associated with the Kape file
Points to files to acquire or to other tkape files
If it points to another tkape file, we bundle them into one TOML file
'''
def parseTargets(targets, path, recreate, quiet, accessor, root=None, enable=False):
    values = []
    search_root = root if root is not None else path.parent

    for entry in targets:
        target_value = {}
        for key, value in entry.items():
            if key == 'Category' or key == 'Comment' or key == 'AlwaysAddToQueue':
                continue
            if '%user%' in str(value):
                value = value.replace('%user%', '*')
            snake_case = "".join("_" + c.lower() if c.isupper() else c for c in list(key))
            target_value[snake_case.strip("_")] = value
            if str(value).endswith(".tkape"):
                if not quiet:
                    print("Found compound target: {}. Category is '{}'. Going to bundle all the tkape files in '{}' into one TOML file".format(value, entry.get('Category'), value))

                find_target = findKapeFile(search_root, value, enable)
                if find_target is None:
                    if not quiet:
                        print("Could not find compound target: {}".format(value))
                    continue
                bundle = parseTKape(find_target, quiet, accessor, root=search_root, enable=enable)
                values = values + bundle["triage"]["targets"]
        
        # If the FileMask is not set. Default is *
        # https://ericzimmerman.github.io/KapeDocs/#!Pages%5C2.1-Targets.md
        # Lets make that explicit
        if target_value.get('file_mask') is None:
            target_value['file_mask'] = "*"

        target_value['recreate_directories'] = recreate

        # If the Recursive is not set. Default is False
        # https://ericzimmerman.github.io/KapeDocs/#!Pages%5C2.1-Targets.md
        # Lets make that explicit
        if target_value.get('recursive') is None:
            target_value['recursive'] = False

        
        # Ensure all paths end with forward or backward slash
        if target_value.get('path') != None:
            if "\\" in target_value['path'] and not target_value['path'].endswith("\\"):
                target_value['path'] = target_value['path'] + "\\"
            elif "/" in target_value['path'] and not target_value['path'].endswith("/"):
                target_value['path'] = target_value['path'] + "/"

        # If running against a disk image. Then there is no C volume (or any drive volume)
        if not accessor.lower().startswith("ntfs") and not accessor.lower().startswith("host"):
            target_value['path'] = target_value['path'].replace("C:\\", "")

        # We do not add .tkape files to our toml output. Unless we want acquire a literal tkape file
        # The tkape targets below are not added
        '''
        Description: Evidence of execution related files
        Author: Eric Zimmerman
        Version: 1.1
        Id: 13ba1e33-4899-4843-adf0-c7e6a20d758a
        RecreateDirectories: true
        Targets:
            -
                Name: Amcache
                Category: ApplicationCompatibility
                Path: Amcache.tkape
            -
                Name: AppCompatPCA
                Category: ApplicationCompatibility
                Path: AppCompatPCA.tkape
            -
                Name: Prefetch
                Category: Prefetch
                Path: Prefetch.tkape
            -
                Name: RecentFileCache
                Category: ApplicationCompatibility
                Path: RecentFileCache.tkape
            -
                Name: Syscache
                Category: Syscache
                Path: Syscache.tkape

        # Documentation
        # ShimCache is not included in this Compound Target, as that would require pulling the entire SYSTEM Registry Hive. To ensure the ShimCache is pulled and parsed, use RegistryHivesSystem.tkape and parse with AppCompatCacheParser.mkape
        '''
        # Instead we bundle them all
        '''
        Description = "Evidence of execution related files"
        Author = "Eric Zimmerman"
        Version = 1.1
        Id = "13ba1e33-4899-4843-adf0-c7e6a20d758a"
        RecreateDirectories = true

        [[Targets]]
        Name = "Amcache"
        Category = "ApplicationCompatibility"
        Path = "C:\\Windows\\AppCompat\\Programs\\"
        FileMask = "Amcache.hve"
        Recursive = false
        AlwaysAddToQueue = false

        [[Targets]]
        Name = "Amcache transaction files"
        Category = "ApplicationCompatibility"
        Path = "C:\\Windows.old\\Windows\\AppCompat\\Programs\\"
        FileMask = "Amcache.hve.LOG*"
        Recursive = false
        AlwaysAddToQueue = false
        .....
        '''
        if ".tkape" in target_value.get("path") and len(Path(target_value.get("path")).parts) == 1:
            continue
        
        override = target_source_override(
            accessor,
            entry,
            target_value.get("path"),
            target_value.get("file_mask"),
        )

        if override is not None:
            target_value["source"] = override
            if not quiet:
                print(
                    "Using {} for target '{}' ({})".format(
                        override,
                        target_value.get("name"),
                        target_value.get("file_mask"),
                    )
                )

        values.append(target_value)

    return values

'''
Override the the default collection source with raw disk access

For KAPE the value "AlwaysAddToQueue" represents raw disk access
'''
def target_source_override(accessor, entry, path, file_mask):
    if not accessor.lower().startswith("host") :
        return None

    use_ntfs = bool(entry.get("AlwaysAddToQueue"))
    if not use_ntfs:
        return None

    drive = drive_from_path(path) or "C"
    return f"ntfs:{drive}"

'''
Return drive letter
'''
def drive_from_path(path):
    if not path:
        return None
    
    match = re.match(r"^([A-Za-z]):", path)
    if match:
        return match.group(1).upper()

    return None

def selectSource(accessor):
    match accessor:
        case "ntfs": 
            drive = input("Provide drive letter> ")
            return f"ntfs:{drive}"
        case "ext4": 
            device = input("Provide device path> ")
            return f"ext4:{device}"
        case "qcow"|"qcow2":
            disk = input("Provide full path to qcow disk> ")
            return f"qcow2:{disk}"
        case "raw": 
            disk = input("Provide full path to raw disk> ")
            return f"raw:{disk}"
        case "vhdx":
            disk = input("Provide full path to vhdx disk> ")
            return f"vhdx:{disk}"
        case _: return "host:"

'''
Convert KAPE files to TOML
'''
def main():
    parser = argparse.ArgumentParser(
        prog="Kape2toml",
        description="Convert KAPE files to TOML format",
        epilog="Created for artemis: https://github.com/puffyCid/artemis",
        formatter_class=argparse.ArgumentDefaultsHelpFormatter
    )

    parser.add_argument('-i', '--input', help="Path to the KapeFiles folder", required=True)
    parser.add_argument('-o', '--output', help="Path to output the TOML files", required=True)
    parser.add_argument('-a', '--accessor', help="Accessor to leverage when acquiring files", 
        choices=["host", "qcow", "qcow2", "raw", "ntfs", "ext4", "vhdx"], default="host")
    parser.add_argument('-e', '--enable', help="Include the disabled KAPE files", action="store_true")
    parser.add_argument('-q', '--quiet', help="Suppress log messages", action="store_true")

    args = parser.parse_args()

    folder = Path(args.input)
    output = Path(args.output)
    accessor = args.accessor
    enable = args.enable
    quiet = args.quiet

    if accessor != "host:":
        accessor = selectSource(accessor)

    print("Scanning folder at {}".format(folder))

    recurseFolder(folder, output, enable, quiet, accessor)
    print("KAPE files converted to TOML files at '{}'".format(output))

if __name__ == "__main__":
    main()