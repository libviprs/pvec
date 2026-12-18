import resource,subprocess,sys
rc=subprocess.call(sys.argv[1:])
print("rc=%d maxrss_kib=%d"%(rc,resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss))
sys.exit(rc)
